//! A scripted run of the real window: press keys, screenshot each step, then check the database.
//!
//! Reached with `cargo run -p lognotes-qt --features driver -- --livetest`. It loads the same
//! `main.qml` the app loads and drives it through the real input path, so what it exercises is what a
//! person gets. Screenshots land in `$TMPDIR/lognotes-livetest/shots/`.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use lognotes_core::{BlockRow, DayMode, Marker, Store};
use serde_json::{Value, json};

use crate::MAIN_QML;
use crate::driver::{self, key, modifier};

/// Call the running app's local agent bridge, as the MCP adapter would.
fn bridge_call(root: &std::path::Path, method: &str, params: Value) -> Result<Value, String> {
    let control_path = root.join("lognotes-agent.json");
    let text = std::fs::read_to_string(&control_path)
        .map_err(|_| format!("no control file at {}", control_path.display()))?;
    let control: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let port = control
        .get("port")
        .and_then(Value::as_u64)
        .ok_or_else(|| "control file has no port".to_string())? as u16;
    let token = control
        .get("token")
        .and_then(Value::as_str)
        .ok_or_else(|| "control file has no token".to_string())?;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(|error| error.to_string())?;
    let body = json!({"method": method, "params": params}).to_string();
    let request = format!(
        "POST /rpc HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|error| error.to_string())?;
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|error| error.to_string())?;
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| "incomplete response".to_string())?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    let body = String::from_utf8_lossy(&raw[split + 4..]).to_string();
    if status == 200 {
        serde_json::from_str(&body).map_err(|error| error.to_string())
    } else {
        let message = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|value| {
                value
                    .get("error")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or(body);
        Err(message)
    }
}

/// Platform chatter the offscreen QPA has no way to avoid. Each entry names a capability the test
/// environment does not have, not something the app can fix; the check ignores it by its opening
/// words. Everything else that carries a QML location, and every binding failure, fails the run.
const ALLOWED_DIAGNOSTICS: &[(&str, &str)] = &[
    (
        "This plugin does not support createPlatformVulkanInstance",
        "the offscreen QPA creates no Vulkan surface",
    ),
    (
        "QVulkanInstance: Failed to initialize Vulkan",
        "the offscreen QPA creates no Vulkan surface",
    ),
    (
        "GLX: No XCB Connection.",
        "the offscreen QPA has no X11 display",
    ),
    (
        "GPUInfo not initialized on GpuInfoUpdate",
        "Qt WebEngine's GPU process has no surface offscreen",
    ),
];

/// What the run printed that QML called a problem: a warning carrying a `qrc:///…qml:<line>:`
/// location, or a binding that failed before it could be assigned. Platform noise is dropped by the
/// allowlist; everything else is the failure the check reports, line by line.
fn qml_diagnostics() -> Vec<String> {
    let mut lines = Vec::new();
    for index in 0..driver::message_count() {
        let line = driver::message_at(index).to_string();
        let line = line.trim();
        if line.is_empty()
            || ALLOWED_DIAGNOSTICS
                .iter()
                .any(|(prefix, _reason)| line.starts_with(prefix))
        {
            continue;
        }
        let located = line.contains("qrc:/") && line.contains(".qml:");
        let binding_failure = line.contains("TypeError:")
            || line.contains("ReferenceError:")
            || line.contains("Cannot read property")
            || line.contains("Cannot assign to non-existent property")
            || line.contains("Unable to assign");
        if located || binding_failure {
            lines.push(line.to_string());
        }
    }
    lines
}

/// The last check every driven run makes: a QML diagnostic means a binding silently did nothing, so
/// the run does not pass while one appeared. The detail prints every offending line.
fn check_qml_diagnostics(check: &mut impl FnMut(&str, bool, String)) {
    let lines = qml_diagnostics();
    let detail = if lines.is_empty() {
        "none".to_string()
    } else {
        format!("{} line(s):\n{}", lines.len(), lines.join("\n"))
    };
    check(
        "the run printed no QML diagnostics",
        lines.is_empty(),
        detail,
    );
}

/// The status line the window is showing under the column, as the checks read it.
fn note() -> String {
    driver::journal_property(&QString::from("note")).to_string()
}

pub fn run() -> ! {
    driver::capture_messages();
    let root = std::env::temp_dir().join("lognotes-livetest");
    let shots = root.join("shots");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&shots).expect("create the livetest directory");
    let database = root.join("lognotes.db");
    lognotes_core::seed_legacy_doing_database(&database)
        .expect("seed a pre-v8 graph with a DOING row");
    crate::journal::set_database_path(database);
    let dump_stub = start_dump_stub();
    write_dump_config(&root, dump_stub.port);
    // The dummy registry feature and fixture bodies exist only for the driver scenario.
    unsafe { std::env::set_var("LOGNOTES_AI_FIXTURE", "1") };

    let _app = QGuiApplication::new();
    let mut engine = QQmlApplicationEngine::new();

    let attached = match engine.as_mut() {
        Some(mut engine) => {
            engine.as_mut().load(&QUrl::from(MAIN_QML));
            // Not `settle()`: it reads the model through the attached root, and there is none yet.
            driver::wait_ms(900);
            driver::attach(&engine)
        }
        None => false,
    };
    assert!(attached, "the QML window did not load");

    let mut failures = 0u32;

    let mut check = |label: &str, ok: bool, detail: String| {
        println!("{} {label}: {detail}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            failures += 1;
        }
    };

    let shot = |name: &str| {
        let path = shots.join(format!("{name}.png"));
        let saved = driver::save_png(&QString::from(path.to_string_lossy().as_ref()));
        println!(
            "shot {name}: {} ({})",
            if saved { "ok" } else { "FAILED" },
            path.display()
        );
    };

    run_open_and_blocks(&root, &mut check, &shot);
    run_sidebar_and_shell(&root, &mut check, &shot);
    run_markdown_and_search(&root, &mut check, &shot);
    run_page_actions(&root, &mut check, &shot);
    run_slash_commands(&root, &mut check, &shot);
    run_images(&root, &mut check, &shot);
    run_settings_and_themes(&root, &mut check, &shot);
    run_backup_export_import_and_restore(&root, &mut check, &shot);
    run_completion_code_and_dump(&root, &mut check, &shot, &dump_stub);
    run_ai_foundation(&root, &mut check, &shot);
    run_day_close(&root, &mut check, &shot);
    run_weekly_review(&root, &mut check, &shot);
    run_project_digest(&root, &mut check, &shot);
    run_board(&root, &mut check, &shot);
    let today = run_remote_work(&root, &mut check, &shot);
    run_completion_and_close(&root, &mut check, &shot, today);

    check_qml_diagnostics(&mut check);
    println!(
        "{}",
        if failures == 0 {
            format!("all steps passed — screenshots in {}", shots.display())
        } else {
            format!(
                "{failures} step(s) failed — screenshots in {}",
                shots.display()
            )
        }
    );
    std::process::exit(if failures == 0 { 0 } else { 1 });
}

fn run_open_and_blocks(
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
    // Scenario: window-chrome / The window draws its own frame on Windows / Linux keeps its frame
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
    // Scenario: window-chrome / The top bar holds search and chrome only / Search reaches the window controls
    // Scenario: window-chrome / The top bar holds search and chrome only / Search keeps its placeholder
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

    // Scenario: block-navigation / Up and Down cross into the neighbouring block at a text edge / Up from the first line
    // Scenario: block-navigation / Up and Down cross into the neighbouring block at a text edge / Down from the last line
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
    // Scenario: accessibility / The shell controls are in the Tab chain / Tab still indents in a block
    // Scenario: keyboard-shortcuts / Tab keeps indenting inside a block editor / Tab in a block indents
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

    // Scenario: block-arrangement / Folding hides a block's children and is remembered / Fold and unfold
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

    // Scenario: block-arrangement / A folded block shows that it hides something / At least a 24 DIP target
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
    // Scenario: accessibility / Custom controls announce a name and a role / Block controls
    let fold_name =
        driver::accessible(&QString::from("foldButton"), 0, &QString::from("name")).to_string();
    let fold_role =
        driver::accessible(&QString::from("foldButton"), 0, &QString::from("role")).to_string();
    check(
        "the fold control announces Fold block and the Button role",
        fold_name == "Fold block" && fold_role == "43",
        format!("name={fold_name:?} role={fold_role}"),
    );
    // Scenario: block-tasks / Only a task draws a checkbox / A plain block has no checkbox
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

    // Scenario: block-arrangement / Folding by keyboard and slash / Fold and unfold by keyboard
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
    // Scenario: block-arrangement / Folding hides a block's children and is remembered / Fold is not an edit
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

    // Scenario: keyboard-shortcuts / The fold shortcut needs a current block / Fold without an editor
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

    // Scenario: keyboard-shortcuts / The fold shortcut needs a current block / No fold behind a modal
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

    // Scenario: keyboard-shortcuts / The fold shortcut needs a current block / Leaf refuses in the note line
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

    // Scenario: block-tasks / Only a task draws a checkbox / A plain block has no checkbox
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

    // Scenario: block-tasks / A block is a task by its task state / A task keeps its state without a date
    // Scenario: block-tasks / Only a task draws a checkbox / Only a task draws a checkbox
    // Scenario: block-tasks / The routes that make, close and remove a task / Ctrl+Enter creates and toggles, never deletes
    // Scenario: block-tasks / The task box is one accessible control / A task box announces itself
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
    // Scenario: block-tasks / Only a task draws a checkbox / The box target
    // Scenario: accessibility / Every custom target is at least 24 DIP / The task box
    let box_hit = driver::named_size(&QString::from("blockCheckHit"), 0).to_string();
    let box_hit_ok = box_hit.split_once('x').is_some_and(|(w, h)| {
        w.parse::<f64>().unwrap_or(0.0) >= 24.0 && h.parse::<f64>().unwrap_or(0.0) >= 24.0
    });
    check(
        "the task box target is at least 24x24 DIP",
        box_hit_ok,
        format!("blockCheckHit {box_hit}"),
    );

    // Scenario: block-tasks / Done and overdue read without colour / Done reads in greyscale
    // Scenario: block-tasks / The routes that make, close and remove a task / Ctrl+Enter creates and toggles, never deletes
    // Scenario: block-tasks / The task box is one accessible control / A task box announces itself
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
        // Scenario: accessibility / Custom controls announce a name and a role / Date cells report the picked day
        check(
            "the date cells announce the formatted date and the picked day",
            !name.is_empty() && name.contains(", ") && role == "29" && selected == "true",
            format!("name={name:?} role={role} selected={selected}"),
        );
        let cell_size = driver::named_size(&QString::from("dateCell"), 0).to_string();
        let cell_ok = cell_size.split_once('x').is_some_and(|(w, h)| {
            w.parse::<f64>().unwrap_or(0.0) >= 24.0 && h.parse::<f64>().unwrap_or(0.0) >= 24.0
        });
        // Scenario: accessibility / Every custom target is at least 24 DIP / The other targets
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

    // Scenario: block-tasks / The agenda lists open scheduled tasks only / The agenda lists open scheduled tasks only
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

    // Scenario: block-tasks / A block is a task by its task state / Scheduling makes a task
    // Scenario: block-tasks / Done and overdue read without colour / Overdue says so
    // Scenario: block-tasks / The task box is one accessible control / An agenda row is the same control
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

    // Scenario: block-tasks / Done and overdue read without colour / Done reads in greyscale
    // Scenario: block-tasks / Done and overdue read without colour / A done task is never overdue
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

    // Scenario: block-tasks / The routes that make, close and remove a task / The box toggles done
    // Scenario: block-tasks / The agenda lists open scheduled tasks only / Reopening a task brings it back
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

    // Scenario: block-tasks / A block is a task by its task state / A task keeps its state without a date
    // Scenario: block-tasks / A block is a task by its task state / Clearing a date leaves the task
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

    // Scenario: block-tasks / The routes that make, close and remove a task / Slash commands set each state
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

    // Scenario: block-tasks / Only a task draws a checkbox / A plain block has no checkbox
    // Scenario: block-tasks / The routes that make, close and remove a task / Remove task returns the block to plain
    // Scenario: block-tasks / The routes that make, close and remove a task / Slash commands set each state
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
    // Scenario: whiteboard-canvas / A board is its own page / A page stays a page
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

fn run_sidebar_and_shell(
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
    // Scenario: sidebar-navigation / The pinned section is keyboard reachable / Tab walks the pinned section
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
    // Scenario: accessibility / The focused control has a visible ring / A visible focus ring
    // Scenario: keyboard-shortcuts / Tab keeps indenting inside a block editor / The shell is reached from search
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
    // Scenario: accessibility / Custom controls announce a name and a role / Page and shell controls
    // Scenario: accessibility / Custom controls announce a name and a role / A disabled history control is not an action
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
    // Scenario: accessibility / Custom controls announce a name and a role / Collections, fields and dialogs
    // Scenario: accessibility / Custom controls announce a name and a role / Glyphs carry written names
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
    // Scenario: accessibility / Every custom target is at least 24 DIP / The other targets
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
    // Scenario: accessibility / The shell controls are in the Tab chain / Star from the keyboard
    // Scenario: keyboard-shortcuts / Enter and Space activate the focused control / Enter activates a focused shell control
    // Scenario: keyboard-shortcuts / Enter and Space activate the focused control / Space activates a focused shell control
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
    // Scenario: accessibility / The focused control has a visible ring / A visible focus ring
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
    // Scenario: accessibility / The shell controls are in the Tab chain / Page menu from the keyboard
    // Scenario: page-lifecycle / Page actions live on the page they change / Header actions from the keyboard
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
    // Scenario: whiteboard-canvas / A board is its own page / A page stays a page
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
    // Scenario: sidebar-navigation / The pinned section is keyboard reachable / Enter opens the destination
    // Scenario: sidebar-navigation / The collections are one Tab station / One station, arrow navigation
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

    // Scenario: sidebar-navigation / The sidebar collapses and returns / Hide and show with Ctrl+B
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

    // Scenario: sidebar-navigation / The sidebar collapses and returns / Hide and show with Ctrl+B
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

    // Scenario: window-chrome / The top bar holds search and chrome only / Ctrl+K focuses search outside an editor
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

    // Scenario: keyboard-shortcuts / Shortcuts help opens from the keyboard / Ctrl+/ opens help
    // Scenario: keyboard-shortcuts / Help entries are grouped by context / Entries are grouped by context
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
    // Scenario: keyboard-shortcuts / Help entries are grouped by context / The focus route is documented
    // Scenario: block-tasks / DOING is gone from every surface / Help wording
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
    // Scenario: keyboard-shortcuts / Escape closes help and returns focus / Escape returns focus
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
    // Scenario: keyboard-shortcuts / Shortcuts help opens from the keyboard / ? opens help outside a text entry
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
    // Scenario: keyboard-shortcuts / Escape closes help and returns focus / Escape returns focus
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

    // Scenario: sidebar-navigation / The sidebar collapses and returns / Hide and show with the toggle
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
    // Scenario: sidebar-navigation / The theme control is pinned at the foot / Switch the theme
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

    // Scenario: custom-themes / Choosing and editing themes in the window / Quick picker from the keyboard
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

    // Scenario: page-lifecycle / Page actions live on the page they change / Header actions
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
    // Scenario: sidebar-navigation / The collections scroll beneath the destinations / Long collections
    // Scenario: sidebar-navigation / The theme control is pinned at the foot / Switch the theme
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

    // Scenario: sidebar-navigation / Primary destinations sit above the collections / Journal from the sidebar
    // Scenario: journal-navigation / The journal is one step away / Back to the journal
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

fn run_markdown_and_search(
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

    // Scenario: window-chrome / The top bar holds search and chrome only / Ctrl+K focuses search outside an editor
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

fn run_page_actions(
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
    // Scenario: dialog-presentation / Dialogs follow the active theme / Light theme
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
    // Scenario: dialog-presentation / Dialogs follow the active theme / Dark theme
    // Scenario: whiteboard-canvas / The board follows the window theme and keyboard / Light and dark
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
    // Scenario: dialog-presentation / Theming does not change dialog interaction / Rename keeps its keyboard path
    driver::click_named(&QString::from("renamePageField"), 0);
    driver::settle();
    driver::press_key(key::A, modifier::CTRL);
    driver::type_text(&QString::from("Renamed Project"));
    driver::press_key(key::RETURN, modifier::NONE);
    // Not a bare "could not": an earlier refusal (the fold leaf note) still sits in the note line.
    wait_until(|| {
        action_note().starts_with("Renamed") || action_note().starts_with("could not rename")
    });
    // Scenario: page-lifecycle / Page actions live on the page they change / Successful rename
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
    // Scenario: page-lifecycle / Page actions live on the page they change / Successful delete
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
    // Scenario: sidebar-navigation / Creation and date navigation are first-class destinations / New board from the sidebar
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
    // Scenario: sidebar-navigation / Creation and date navigation are first-class destinations / Go to date from the sidebar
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

    // Scenario: journal-navigation / A date can be opened from the journal / Today and the future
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
    // Scenario: journal-navigation / An unwritten day opens without creating a row / First keystroke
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

fn run_slash_commands(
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
    // Scenario: block-tasks / The routes that make, close and remove a task / Slash commands set each state
    check(
        "a slash command marks the block and eats the token it replaced",
        todos_now == todo_before + 1 && !after_menu.iter().any(|text| text.contains('/')),
        format!("blocks={after_menu:?} todos {todo_before} -> {todos_now}"),
    );

    // Scenario: block-navigation / Selection and popups keep their keys / A menu is open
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
    // Scenario: block-arrangement / Folding by keyboard and slash / Fold and unfold by slash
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
    // Scenario: block-arrangement / Folding by keyboard and slash / Slash fold on a leaf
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
    // Scenario: block-arrangement / Slash delete removes a block and its subtree / Delete a subtree in one undo step
    check(
        "slash delete removes the block, its child and its token",
        page_contents("Delete Slash Test") == ["slice after"],
        format!("blocks={:?}", page_contents("Delete Slash Test")),
    );
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    // Scenario: block-arrangement / Slash delete removes a block and its subtree / First block delete undoes cleanly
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
    // Scenario: block-arrangement / Slash delete removes a block and its subtree / Caret lands on a neighbour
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
    // Scenario: block-arrangement / Slash indent and outdent are one undo step / Slash indent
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
    // Scenario: block-arrangement / Slash indent and outdent are one undo step / Slash outdent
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
    // Scenario: block-arrangement / Slash delete removes a block and its subtree / Placeholder delete keeps its text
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

    // Scenario: journal-navigation / A written day opens as its page / Date link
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
fn png_file(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    fn crc32(bytes: &[u8]) -> u32 {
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
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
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

fn run_images(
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
    // Scenario: block-images / Paste, drop, and the slash command insert an image / Paste a screenshot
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
    // Scenario: block-images / Images draw under the block, words elsewhere / Editing beside the image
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
    // Scenario: block-images / Paste, drop, and the slash command insert an image / Paste text is unchanged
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
    // Scenario: block-images / Paste, drop, and the slash command insert an image / Image and text on the clipboard paste the text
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
    // Scenario: block-images / Paste, drop, and the slash command insert an image / Drop a file on a block at rest
    // Scenario: block-images / Paste, drop, and the slash command insert an image / Drop several files, one of them not an image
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
    // Scenario: block-images / Images draw under the block, words elsewhere / A wide screenshot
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
    // Scenario: block-images / Paste, drop, and the slash command insert an image / Drop where no block is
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
    // Scenario: block-images / Paste, drop, and the slash command insert an image / Slash command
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
    // Scenario: block-images / Only bounded raster images are stored / A renamed file is refused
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
    // Scenario: block-images / Images draw under the block, words elsewhere / A block that is only an image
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
    // Scenario: block-images / An image is Markdown in the block text / Missing image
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
    // Scenario: block-images / Images draw under the block, words elsewhere / The text line hides the reference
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
    // Scenario: block-images / An image is Markdown in the block text / The hash is not searchable, the alt text is
    check(
        "a search match in alt text is highlighted in the snippet",
        snippet.contains("background-color") && snippet.contains(">quixotic</span>"),
        format!("snippet={snippet:?}"),
    );

    // Back to the journal for the scenarios that follow.
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
}

fn run_settings_and_themes(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    // ---- the settings page: what it shows, and the three things it does ----------------------
    // Scenario: sidebar-navigation / Primary destinations sit above the collections / Settings from the sidebar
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

    // Scenario: window-chrome / The top bar holds search and chrome only / Ctrl+K focuses search outside an editor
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

    // Scenario: keyboard-shortcuts / The schedule shortcut needs a current block / No current block opens nothing
    driver::press_key(key::S, modifier::CTRL | modifier::SHIFT);
    driver::wait_ms(400);
    check(
        "ctrl+shift+s in settings opens no schedule picker",
        !driver::visible(&QString::from("datePopupContent")),
        format!("focus={}", driver::focus_name()),
    );

    // Scenario: keyboard-shortcuts / The fold shortcut needs a current block / No current block in Settings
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

    // Scenario: note-storage / Settings shows storage use / Settings shows disk use
    // Scenario: note-storage / Settings shows storage use / Refreshes do not block the window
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
    // Scenario: app-identity / Settings shows the build that is running / Settings identifies the build
    // Scenario: app-identity / Settings shows the build that is running / The version follows the build
    // Scenario: app-identity / Settings shows the build that is running / Offline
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

    // Scenario: whiteboard-canvas / The board follows the window theme and keyboard / Light and dark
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
    // Scenario: accessibility / Note text scales / Raise and lower the size
    // Scenario: accessibility / Note text scales / The size is remembered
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
    // Scenario: accessibility / Note text scales / The range ends
    // Scenario: accessibility / Note text scales / The font sample follows the size
    check(
        "the size stops at 24 and the font sample follows it",
        at_top && preview_size == 24,
        format!("shown={:?} preview={preview_size}", size_value()),
    );
    // Scenario: dialog-presentation / Dialogs share the window's surface and controls / A focused control in a dialog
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
    // Scenario: accessibility / Note text scales / Raise and lower the size
    // Scenario: accessibility / Note text scales / The range ends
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
    // Scenario: block-tasks / The theme preview draws the task boxes / The preview shows both task boxes
    // Scenario: block-tasks / DOING is gone from every surface / No surface offers DOING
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
    // Scenario: custom-themes / Choosing and editing themes in the window / Editor preview and reset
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
    // Scenario: custom-themes / Weak contrast warns and very weak contrast blocks saving / Warning on a weak pair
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
    // Scenario: custom-themes / Weak contrast warns and very weak contrast blocks saving / Contrast blocking a save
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
    // Scenario: custom-themes / Choosing and editing themes in the window / Escape asks before discarding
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
    // Scenario: custom-themes / Choosing and editing themes in the window / Apply a custom theme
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
    // Scenario: custom-themes / The note font can live inside a theme / Missing family falls back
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
    // Scenario: custom-themes / Density is part of a theme / Changing density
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
    // Scenario: custom-themes / A broken theme setting falls back to Light / Unknown active id
    // Scenario: custom-themes / A broken theme setting falls back to Light / Journal still opens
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

    // Scenario: custom-themes / Choosing and editing themes in the window / Picker lists custom themes before the fancy built-ins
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

    // Scenario: custom-themes / Choosing and editing themes in the window / Applying a fancy theme from Settings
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

    // Scenario: custom-themes / The note font can live inside a theme / Activating Tokyo Night writes its preset font
    // Scenario: custom-themes / The note font can live inside a theme / The font picker can change a fancy theme's font after activation
    // Scenario: custom-themes / The note font can live inside a theme / Activating Light does not erase the written font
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
    // Scenario: custom-themes / Choosing and editing themes in the window / Changing the base keeps typed overrides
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
    // Scenario: custom-themes / Choosing and editing themes in the window / Token reset returns to the Nord value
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

fn run_backup_export_import_and_restore(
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
    // Scenario: block-tasks / DOING is gone from every surface / No surface offers DOING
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
    // Scenario: markdown-portability / Export writes images in an assets folder / Export writes the assets folder
    // Scenario: markdown-portability / Import and export report what moved / Missing images are in the counts
    check(
        "export writes the assets folder and counts images and the missing one",
        asset_files > 0 && note().contains("image") && note().contains("1 image missing"),
        format!("assets={asset_files} note={:?}", note()),
    );

    // Scenario: block-tasks / Import and export speak two task states / Export keeps working with Logseq
    // Scenario: markdown-portability / Export writes the whole graph in Logseq's shape / Task markers export as TODO and DONE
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
    // Scenario: whiteboard-canvas / The board follows the window theme and keyboard / Light and dark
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
    // Scenario: whiteboard-canvas / The board follows the window theme and keyboard / Light and dark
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
    // Scenario: agent-bridge / The bridge exists only while LogNotes is running / App ready
    // Scenario: agent-bridge / The bridge exposes only named agent operations / Documented operation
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
    // Scenario: block-tasks / An agent task is an undated task / An agent task is an undated task
    // Scenario: block-tasks / The agenda lists open scheduled tasks only / The agenda lists open scheduled tasks only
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

    // Scenario: agent-bridge / An agent write is one undoable action / Undo a consolidation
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

    // Scenario: block-tasks / DOING is gone from every surface / Existing DOING rows open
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

    // Scenario: block-tasks / Import and export speak two task states / A dated unmarked bullet imports as a task
    // Scenario: markdown-portability / Import reads a Logseq 0.x folder tolerantly / A dated unmarked bullet imports as a task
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
        backups_dir.join(crate::backup::CHECK_FAILURE_MARKER),
        format!("{failed_name}\n"),
    )
    .expect("the failure marker");
    std::fs::write(
        backups_dir.join(crate::backup::FAILED_COPIES_FILE),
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
    // Scenario: note-storage / A failed backup check is shown in Settings and at startup / Daily backup fails its check
    // Scenario: note-storage / Backup rows show their kind and state / A copy that failed its check is marked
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

    // Scenario: note-storage / Backups are verified before they are trusted / Restore checks before touching live files
    // Scenario: note-storage / Backups are verified before they are trusted / Restore of a corrupt backup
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

    let _ = std::fs::remove_file(backups_dir.join(crate::backup::CHECK_FAILURE_MARKER));
    let _ = std::fs::remove_file(backups_dir.join(crate::backup::FAILED_COPIES_FILE));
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

fn run_completion_code_and_dump(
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
    // Scenario: link-authoring / Typing `[[` opens page completion / Start a link
    driver::type_text(&QString::from("[[Rest"));
    driver::settle();
    check(
        "typing [[ offers the pages in the graph",
        driver::visible(&QString::from("linkRow")),
        format!("focus={}", driver::focus_name()),
    );
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    // Scenario: link-authoring / Committing inserts a complete link / Choose a page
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
    // Scenario: link-authoring / Committing inserts a complete link / A new name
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
    // Scenario: accessibility / Every custom target is at least 24 DIP / The dump selection icon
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

fn ai_state() -> Value {
    serde_json::from_str(&driver::journal_property(&QString::from("ai_state")).to_string())
        .unwrap_or(Value::Null)
}

fn ai_feature(id: &str) -> Value {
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

fn ai_setting(feature_id: &str, key: &str) -> Value {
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

struct AiProbeStub {
    port: u16,
    seen: std::sync::mpsc::Receiver<String>,
}

fn start_ai_probe_stub() -> AiProbeStub {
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

fn write_ai_config(root: &std::path::Path, port: u16, model: &str, session: bool) {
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

fn run_ai_foundation(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    let config_path = root.join("lognotes-ai.json");
    let saved_config = root.join("lognotes-ai.json.saved");
    let _ = std::fs::remove_file(&saved_config);
    let _ = std::fs::rename(&config_path, &saved_config);

    // ---- unconfigured: the entry says so, opens the sub-view, and sends nothing ------------
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    let status = driver::named_text(&QString::from("aiSettingsStatus"), 0).to_string();
    let no_provider_listener = TcpListener::bind("127.0.0.1:0").expect("a quiet listener");
    no_provider_listener
        .set_nonblocking(true)
        .expect("non-blocking listener");
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::focus_name().to_string() == "aiBackButton");
    let missing = driver::named_text(&QString::from("aiProviderMissing"), 0).to_string();
    let path_line = driver::named_text(&QString::from("aiProviderPath"), 0).to_string();
    let open_folder = driver::visible(&QString::from("aiProviderOpenFolder"));
    let no_test_button = !driver::visible(&QString::from("aiTestConnection"));
    shot("ai-01-unconfigured");
    check(
        "AI entry and sub-view show the unconfigured state with its expected path",
        status == "No provider configured."
            && missing == "No provider configured"
            && path_line.ends_with("lognotes-ai.json")
            && open_folder
            && no_test_button
            && driver::focus_name().to_string() == "aiBackButton",
        format!(
            "status={status:?} missing={missing:?} path={path_line:?} open={open_folder} no_test={no_test_button} focus={}",
            driver::focus_name()
        ),
    );
    // Toggles remain configurable and nothing is sent: point the config at the fake listener's
    // port, then flip a feature switch and assert the listener saw zero connections.
    let quiet_port = no_provider_listener
        .local_addr()
        .expect("quiet address")
        .port();
    write_ai_config(root, quiet_port, "quiet-model", true);
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 420.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    driver::settle();
    let toggled_on = ai_feature("day_close")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true);
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    driver::settle();
    let toggled_off = ai_feature("day_close")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(false);
    let no_connection = no_provider_listener.accept().is_err();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    wait_until(|| driver::focus_name().to_string() == "aiFeaturesButton");
    check(
        "toggles stay configurable and make no request to the configured listener",
        toggled_on
            && toggled_off
            && no_connection
            && driver::focus_name().to_string() == "aiFeaturesButton",
        format!(
            "on={toggled_on} off={toggled_off} no_connection={no_connection} focus={}",
            driver::focus_name()
        ),
    );

    // ---- invalid file: ConfigError verbatim, no Test button -------------------------------
    std::fs::write(&config_path, "{ not json").expect("write invalid AI config");
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    let expected_error = lognotes_core::Config::load(&config_path)
        .expect_err("invalid config")
        .to_string();
    let shown_error = driver::named_text(&QString::from("aiProviderError"), 0).to_string();
    check(
        "an invalid provider file shows its ConfigError sentence verbatim",
        shown_error == expected_error && !driver::visible(&QString::from("aiTestConnection")),
        format!("shown={shown_error:?} expected={expected_error:?}"),
    );
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();

    // ---- valid file: host + model, never headers or keys; Test connection -----------------
    let probe = start_ai_probe_stub();
    write_ai_config(root, probe.port, "ai-model", true);
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    let provider_line = driver::named_text(&QString::from("aiProviderLine"), 0).to_string();
    let state_text = driver::journal_property(&QString::from("ai_state")).to_string();
    let provider_clean = !state_text.contains("livetest-secret")
        && !state_text.contains("Authorization")
        && !state_text.contains("x-ai-session");
    driver::click_named(&QString::from("aiTestConnection"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiTestStatus"), 0)
            .to_string()
            .starts_with("Connected · ")
    });
    let connected = driver::named_text(&QString::from("aiTestStatus"), 0).to_string();
    let first_request = probe
        .seen
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap_or_default();
    let first_body: Value = first_request
        .split_once("\r\n\r\n")
        .and_then(|(_, body)| serde_json::from_str(body).ok())
        .unwrap_or(Value::Null);
    let json_mode = first_body
        .pointer("/response_format/type")
        .and_then(Value::as_str)
        == Some("json_object");
    let token_cap = first_body.get("max_tokens").and_then(Value::as_u64) == Some(16);
    shot("ai-02-connected");
    driver::click_named(&QString::from("aiTestConnection"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiTestStatus"), 0)
            .to_string()
            .starts_with("the model refused")
    });
    let failed = driver::named_text(&QString::from("aiTestStatus"), 0).to_string();
    let _ = probe.seen.recv_timeout(std::time::Duration::from_secs(5));
    check(
        "valid provider shows host and model without headers; Test connection speaks JSON mode and reports errors",
        provider_line == format!("Provider: 127.0.0.1:{} · ai-model", probe.port)
            && provider_clean
            && connected.starts_with("Connected · ")
            && json_mode
            && token_cap
            && failed == "the model refused the credentials (401): bad key",
        format!(
            "line={provider_line:?} clean={provider_clean} connected={connected:?} json={json_mode} cap={token_cap} failed={failed:?}"
        ),
    );

    // ---- session_id: normal field with a session block, inert caption without one --------
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSettings_day_close"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiSessionField_day_close")));
    let session_field = driver::visible(&QString::from("aiSessionField_day_close"));
    let session_inert_off = !driver::visible(&QString::from("aiSessionInert_day_close"));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    write_ai_config(root, probe.port, "ai-model", false);
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSettings_day_close"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiSessionInert_day_close")));
    let inert_text = driver::named_text(&QString::from("aiSessionInert_day_close"), 0).to_string();
    let session_field_off = !driver::visible(&QString::from("aiSessionField_day_close"));
    check(
        "session_id is a field with a session block and an inert caption without one",
        session_field
            && session_inert_off
            && session_field_off
            && inert_text
                == "No session header configured in lognotes-ai.json — this setting has no effect",
        format!(
            "field={session_field} inert_off={session_inert_off} field_off={session_field_off} text={inert_text:?}"
        ),
    );
    // Restore the session block for the remaining checks.
    write_ai_config(root, probe.port, "ai-model", true);
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();

    // ---- feature rows and schema-driven dummy controls ------------------------------------
    let day_close = ai_feature("day_close");
    let privacy = driver::named_text(&QString::from("aiFeaturePrivacy_day_close"), 0).to_string();
    let switch_role = driver::accessible(
        &QString::from("aiFeatureSwitch_day_close"),
        0,
        &QString::from("role"),
    )
    .to_string();
    let switch_name = driver::accessible(
        &QString::from("aiFeatureSwitch_day_close"),
        0,
        &QString::from("name"),
    )
    .to_string();
    let switch_checked = driver::accessible(
        &QString::from("aiFeatureSwitch_day_close"),
        0,
        &QString::from("checked"),
    )
    .to_string();
    check(
        "feature rows carry blurb, what leaves the machine and a labelled switch",
        day_close.get("title").and_then(Value::as_str) == Some("Day close")
            && privacy.contains("What leaves the machine:")
            && privacy.contains(
                "the day's blocks, plus its open scheduled tasks (due or overdue on that day).",
            )
            && switch_name == "Day close"
            && switch_checked == "false"
            && switch_role == "135",
        format!(
            "privacy={privacy:?} role={switch_role} name={switch_name:?} checked={switch_checked}"
        ),
    );

    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSettings_dummy_preview"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    let controls_present = driver::visible(&QString::from("aiSetting_dummy_preview_flag_control"))
        && driver::visible(&QString::from("aiSetting_dummy_preview_label_field"))
        && driver::visible(&QString::from("aiSetting_dummy_preview_limit_inc"))
        && driver::visible(&QString::from("aiSetting_dummy_preview_style_option_full"))
        && driver::visible(&QString::from(
            "aiSetting_dummy_preview_schedule_mode_weekly",
        ))
        && driver::visible(&QString::from("aiScheduleTime_dummy_preview"))
        && driver::visible(&QString::from("aiListAdd_dummy_preview_tags"));
    check(
        "the dummy feature renders every schema control from data",
        controls_present,
        format!("present={controls_present}"),
    );

    driver::click_named(&QString::from("aiSetting_dummy_preview_flag_control"), 0);
    driver::settle();
    wait_until(|| ai_setting("dummy_preview", "flag") == json!(true));
    driver::click_named(&QString::from("aiSetting_dummy_preview_label_field"), 0);
    driver::settle();
    driver::press_key(key::A, modifier::CTRL);
    driver::type_text(&QString::from("hello"));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| ai_setting("dummy_preview", "label") == json!("hello"));
    driver::click_named(&QString::from("aiSetting_dummy_preview_limit_inc"), 0);
    wait_until(|| ai_setting("dummy_preview", "limit") == json!(6));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    driver::click_named(
        &QString::from("aiSetting_dummy_preview_style_option_full"),
        0,
    );
    wait_until(|| ai_setting("dummy_preview", "style") == json!("full"));
    driver::click_named(
        &QString::from("aiSetting_dummy_preview_schedule_mode_weekly"),
        0,
    );
    wait_until(|| {
        ai_setting("dummy_preview", "schedule")
            .pointer("/mode")
            .and_then(Value::as_str)
            == Some("weekly")
    });
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    driver::click_named(
        &QString::from("aiSetting_dummy_preview_schedule_day_wed"),
        0,
    );
    wait_until(|| {
        ai_setting("dummy_preview", "schedule")
            .pointer("/day")
            .and_then(Value::as_str)
            == Some("wed")
    });
    driver::click_named(&QString::from("aiScheduleTime_dummy_preview"), 0);
    driver::press_key(key::A, modifier::CTRL);
    driver::type_text(&QString::from("07:30"));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| {
        ai_setting("dummy_preview", "schedule")
            .pointer("/time")
            .and_then(Value::as_str)
            == Some("07:30")
    });
    // Malformed time is refused with the inline message and the old value stays.
    driver::click_named(&QString::from("aiScheduleTime_dummy_preview"), 0);
    driver::press_key(key::A, modifier::CTRL);
    driver::type_text(&QString::from("7:3"));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| {
        driver::named_text(&QString::from("aiScheduleTimeError_dummy_preview"), 0).to_string()
            == "Write the time as 24 hours, like 07:30."
    });
    let old_time = ai_setting("dummy_preview", "schedule")
        .pointer("/time")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    driver::click_named(&QString::from("aiListAdd_dummy_preview_tags"), 0);
    driver::settle();
    wait_until(|| driver::focus_name().to_string() == "aiListField_dummy_preview_tags");
    let list_focus = driver::focus_name().to_string();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    driver::type_text(&QString::from("extra"));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| {
        ai_setting("dummy_preview", "tags")
            .as_array()
            .is_some_and(|tags| tags.iter().any(|tag| tag == "extra"))
    });
    let list_saved = ai_setting("dummy_preview", "tags")
        .as_array()
        .is_some_and(|tags| tags.iter().any(|tag| tag == "extra"));
    shot("ai-03-settings");
    check(
        "schema controls save and malformed schedule time is refused inline",
        ai_setting("dummy_preview", "flag") == json!(true)
            && ai_setting("dummy_preview", "label") == json!("hello")
            && ai_setting("dummy_preview", "limit") == json!(6)
            && ai_setting("dummy_preview", "style") == json!("full")
            && old_time == "07:30"
            && list_saved
            && list_focus == "aiListField_dummy_preview_tags",
        format!(
            "time={old_time:?} list={list_saved} focus={list_focus:?} label={:?}",
            ai_setting("dummy_preview", "label")
        ),
    );
    // Reopening the sub-view re-renders the persisted values.
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSettings_dummy_preview"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiSetting_dummy_preview_label_field")));
    wait_until(|| driver::visible(&QString::from("aiScheduleTime_dummy_preview")));
    let reopened_text =
        driver::named_text(&QString::from("aiSetting_dummy_preview_label_field"), 0).to_string();
    let reopened_time =
        driver::named_text(&QString::from("aiScheduleTime_dummy_preview"), 0).to_string();
    check(
        "schema control values persist after reopening the sub-view",
        reopened_text == "hello" && reopened_time == "07:30",
        format!("label={reopened_text:?} time={reopened_time:?}"),
    );

    // ---- purge captions and modal ---------------------------------------------------------
    // Collapse dummy and scroll to day_close and dump.
    driver::click_named(&QString::from("aiFeatureSettings_dummy_preview"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });
    let dump_caption_before =
        driver::named_text(&QString::from("aiFeaturePurgeCaption_dump"), 0).to_string();
    let day_caption_before =
        driver::named_text(&QString::from("aiFeaturePurgeCaption_day_close"), 0).to_string();
    driver::click_named(&QString::from("aiFeatureSwitch_dump"), 0);
    driver::settle();
    let dump_off_no_modal = !driver::visible(&QString::from("aiPurgeDialog"))
        && ai_feature("dump").get("enabled").and_then(Value::as_bool) == Some(false);
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("pending"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    let day_caption_pending =
        driver::named_text(&QString::from("aiFeaturePurgeCaption_day_close"), 0).to_string();
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    let modal_body = driver::named_text(&QString::from("aiPurgeBody"), 0).to_string();
    let modal_open = driver::visible(&QString::from("aiPurgeContent"));
    shot("ai-04-purge-modal");
    driver::click_named(&QString::from("aiPurgeCancel"), 0);
    driver::settle();
    let cancel_kept = ai_feature("day_close")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true);
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    driver::click_named(&QString::from("aiPurgeConfirm"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(false)
            && ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
    });
    let status_after_purge =
        driver::named_text(&QString::from("aiFeatureStatus_day_close"), 0).to_string();
    let run_log_kept = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        !store.ai_run_log().expect("run log").is_empty()
    };
    check(
        "purge captions and modal follow badge_source and unaccepted pending counts",
        dump_caption_before.contains("keeps no results waiting")
            && day_caption_before
                == "Turning this off deletes any unreviewed results from this feature."
            && dump_off_no_modal
            && day_caption_pending == "1 unreviewed result will be deleted if you turn this off."
            && modal_open
            && modal_body
                == "1 unreviewed result from Day close will be deleted. Your notes, accepted results and run history stay."
            && cancel_kept
            && status_after_purge == "Off. 1 unreviewed result deleted."
            && run_log_kept,
        format!(
            "dump_before={dump_caption_before:?} day_before={day_caption_before:?} dump_off={dump_off_no_modal} day_pending={day_caption_pending:?} modal={modal_open} body={modal_body:?} kept={cancel_kept} status={status_after_purge:?} log={run_log_kept}"
        ),
    );

    // Master switch modal only when a badge_source != none feature is on and pending > 0.
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("pending"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    let master_caption = driver::named_text(&QString::from("aiMasterCaption"), 0).to_string();
    driver::click_named(&QString::from("aiMasterSwitch"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    let master_modal_title = driver::named_string(
        &QString::from("aiPurgeContent"),
        &QString::from("dialogTitle"),
    )
    .to_string();
    driver::click_named(&QString::from("aiPurgeCancel"), 0);
    driver::settle();
    let master_kept = ai_state().get("enabled").and_then(Value::as_bool) == Some(true);
    driver::click_named(&QString::from("aiMasterSwitch"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    driver::click_named(&QString::from("aiPurgeConfirm"), 0);
    wait_until(|| {
        ai_state().get("enabled").and_then(Value::as_bool) == Some(false)
            && ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
    });
    let master_status = driver::named_text(&QString::from("aiMasterStatus"), 0).to_string();
    let master_hint = driver::visible(&QString::from("aiMasterOffHint"));
    let feature_disabled = driver::accessible(
        &QString::from("aiFeatureSwitch_day_close"),
        0,
        &QString::from("disabled"),
    )
    .to_string()
        == "true";
    check(
        "master purge modal appears only with pending results from a badge feature that is on",
        master_caption.contains("1 unreviewed result will be deleted.")
            && master_modal_title == "Turn off AI features?"
            && master_kept
            && master_status == "Off. 1 unreviewed result deleted."
            && master_hint
            && feature_disabled,
        format!(
            "caption={master_caption:?} title={master_modal_title:?} kept={master_kept} status={master_status:?} hint={master_hint} disabled={feature_disabled}"
        ),
    );
    driver::click_named(&QString::from("aiMasterSwitch"), 0);
    wait_until(|| ai_state().get("enabled").and_then(Value::as_bool) == Some(true));
    // Leaving one prepared result waiting shows it under WAITING FOR REVIEW in the sub-view.
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("pending"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiWaitingLabel")));
    let waiting_label = driver::named_text(&QString::from("aiWaitingLabel"), 0).to_string();
    let waiting_review = driver::visible(&QString::from("aiWaitingReview"));
    shot("ai-05-waiting-review");
    check(
        "the sub-view lists a prepared result under WAITING FOR REVIEW",
        waiting_label.starts_with("Day close · ") && waiting_review,
        format!("label={waiting_label:?} review={waiting_review}"),
    );
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    driver::close_settings();
    driver::settle();

    // ---- pending result row, waiting list, and rejecting removes the row -----------------
    wait_until(|| driver::visible(&QString::from("aiPendingStripLabel")));
    let strip_text = driver::named_text(&QString::from("aiPendingStripLabel"), 0).to_string();
    let no_auto_dialog = !driver::visible(&QString::from("aiTreeList"))
        && !driver::visible(&QString::from("aiFixtureBody"));
    shot("ai-05-pending-strip");
    driver::click_named(&QString::from("aiPendingStrip"), 0);
    wait_until(|| driver::visible(&QString::from("aiFixtureBody")));
    let pending_title = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    let focus_body = driver::focus_name().to_string();
    driver::press_key(key::ESCAPE, modifier::NONE);
    wait_until(|| {
        ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
            && !driver::visible(&QString::from("aiFixtureBody"))
    });
    let strip_gone = !driver::visible(&QString::from("aiPendingStripLabel"));
    check(
        "a pending run never auto-opens; the strip opens it and rejecting removes the row",
        strip_text == "AI · Day close is ready to review"
            && no_auto_dialog
            && pending_title.starts_with("Day close · ")
            && strip_gone,
        format!(
            "strip={strip_text:?} no_auto={no_auto_dialog} title={pending_title:?} focus={focus_body:?} gone={strip_gone}"
        ),
    );

    // ---- confirm before sending, frame states, counters, errors and tree-line body --------
    let run_log_before = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        store.ai_run_log().expect("run log").len()
    };
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("confirm"));
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "aiConfirmCancel");
    let confirm_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let confirm_focus = driver::focus_name().to_string();
    let confirm_clean = !driver::journal_property(&QString::from("ai_state"))
        .to_string()
        .contains("livetest-secret");
    shot("ai-06-confirm");
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    let run_log_after_cancel = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        store.ai_run_log().expect("run log").len()
    };
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("confirm"));
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let sent_result = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    check(
        "confirm before sending shows the exact pre-send line; Cancel writes no row and Send shows the result",
        confirm_line
            == format!(
                "Sending 42 blocks from 2026-12-22 to 2026-12-28 to 127.0.0.1:{} · ai-model.",
                probe.port
            )
            && confirm_focus == "aiConfirmCancel"
            && confirm_clean
            && run_log_before == run_log_after_cancel
            && sent_result == "Closed the day.",
        format!(
            "line={confirm_line:?} focus={confirm_focus} clean={confirm_clean} rows={run_log_before}/{run_log_after_cancel} result={sent_result:?}"
        ),
    );

    // Counters: fixed order, units, zeros omitted, days 0 form.
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("counters"));
    wait_until(|| driver::visible(&QString::from("aiCounters")));
    let counters = driver::named_text(&QString::from("aiCounters"), 0).to_string();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    driver::call_journal(
        &QString::from("ai_fixture"),
        &QString::from("counters_days_zero"),
    );
    wait_until(|| driver::visible(&QString::from("aiCounters")));
    let counters_zero_days = driver::named_text(&QString::from("aiCounters"), 0).to_string();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    check(
        "validation counters render in fixed order with fixed units",
        counters
            == "dropped: 2 items · capped: 1 item · input truncated: 3 blocks across 2 days not sent"
            && counters_zero_days == "input truncated: 3 blocks not sent",
        format!("counters={counters:?} zero_days={counters_zero_days:?}"),
    );

    // Error state: sentence, raw reply, Copy/Copied.
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("error"));
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let error_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let raw_text = driver::named_text(&QString::from("aiRaw"), 0).to_string();
    driver::click_named(&QString::from("aiCopy"), 0);
    wait_until(|| driver::named_text(&QString::from("aiCopy"), 0).to_string() == "Copied");
    let copied = driver::named_text(&QString::from("aiCopy"), 0).to_string();
    driver::wait_ms(2200);
    let copy_reset = driver::named_text(&QString::from("aiCopy"), 0).to_string();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    check(
        "the error state shows the FetchError sentence, raw reply and Copy/Copied",
        error_text == "the model refused the credentials (401): bad key"
            && !raw_text.is_empty()
            && copied == "Copied"
            && copy_reset == "Copy",
        format!("error={error_text:?} raw={raw_text:?} copied={copied:?} reset={copy_reset:?}"),
    );

    // Tree-line body: badge, citations and accessible name; parent uncheck cascades.
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("tree"));
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    wait_until(|| {
        let focus = driver::focus_name().to_string();
        focus == "aiTreeList" || focus == "aiTreeRow"
    });
    let tree_title = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    let tree_focus = driver::focus_name().to_string();
    let row_name =
        driver::accessible(&QString::from("aiTreeRow"), 0, &QString::from("name")).to_string();
    let badge_visible = driver::named_text(&QString::from("aiTreeBadgeText"), 0).to_string();
    let citations_visible = driver::named_text(&QString::from("aiTreeCitations"), 0).to_string();
    driver::press_key(key::SPACE, modifier::NONE);
    driver::settle();
    let after_parent_uncheck = driver::named_text(&QString::from("aiCount"), 0).to_string();
    let sheet_generation = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|value| value.get("generation").and_then(Value::as_u64))
    .unwrap_or(1);
    // A stale accept (older generation) is ignored while the sheet stays open.
    let stale_call = QString::from(format!("[{}]", sheet_generation.saturating_sub(1)).as_str());
    driver::call_host(&QString::from("aiSheetAccept"), &stale_call);
    driver::wait_ms(150);
    let stale_ignored = driver::visible(&QString::from("aiTreeList"));
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    shot("ai-07-tree-fixture");
    check(
        "the shared frame hosts the tree-line body with badges, citations and cascade",
        tree_title.starts_with("Preview feature · ")
            && (tree_focus == "aiTreeList" || tree_focus == "aiTreeRow")
            && row_name.contains("Parent task")
            && row_name.contains("TODO")
            && row_name.contains("new")
            && row_name.contains("[[2026-12-27]]")
            && badge_visible == "new"
            && citations_visible == "[[2026-12-27]] [[2026-12-28]]"
            && after_parent_uncheck == "1 of 3 selected"
            && stale_ignored,
        format!(
            "title={tree_title:?} focus={tree_focus:?} row={row_name:?} badge={badge_visible:?} citations={citations_visible:?} count={after_parent_uncheck:?} stale_ignored={stale_ignored}"
        ),
    );

    // Feature-owned body fixture in the same frame: visible while open, with zero selection
    // leaving Accept disabled and explaining why.
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("body"));
    wait_until(|| driver::visible(&QString::from("aiFixtureBody")));
    let body_visible = driver::visible(&QString::from("aiFixtureBody"));
    let body_text = driver::named_text(&QString::from("aiFixtureBodyText"), 0).to_string();
    let accept_disabled =
        driver::accessible(&QString::from("aiAccept"), 0, &QString::from("disabled")).to_string();
    let accept_description =
        driver::accessible(&QString::from("aiAccept"), 0, &QString::from("description"))
            .to_string();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    let body_closed = !driver::visible(&QString::from("aiFixtureBody"));
    check(
        "the shared frame hosts a feature-owned body fixture and disables empty Accept",
        body_visible
            && body_text.contains("Editable rows")
            && body_closed
            && accept_disabled == "true"
            && accept_description == "Nothing is selected.",
        format!(
            "visible={body_visible} text={body_text:?} closed={body_closed} disabled={accept_disabled} description={accept_description:?}"
        ),
    );

    // Empty result has no body and reduces its actions to Close, focused first.
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("empty"));
    wait_until(|| driver::visible(&QString::from("aiResultClose")));
    wait_until(|| driver::focus_name().to_string() == "aiResultClose");
    let empty_close = driver::visible(&QString::from("aiResultClose"));
    let empty_focus = driver::focus_name().to_string();
    let empty_no_body = !driver::visible(&QString::from("aiFixtureBody"))
        && !driver::visible(&QString::from("aiAccept"));
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    check(
        "an empty result shows Close as its only action and focuses it",
        empty_close && empty_focus == "aiResultClose" && empty_no_body,
        format!("close={empty_close} focus={empty_focus:?} no_body={empty_no_body}"),
    );

    // Restore the original config for the remaining scenarios.
    let _ = std::fs::rename(&saved_config, &config_path);
}

fn run_day_close(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    let config_path = root.join("lognotes-ai.json");
    let saved_config = root.join("lognotes-ai.json.dayclose-saved");
    let _ = std::fs::remove_file(&saved_config);
    let _ = std::fs::rename(&config_path, &saved_config);
    let stub = start_day_close_stub();
    write_ai_config(root, stub.port, "day-close-model", true);
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let today_date = chrono::NaiveDate::parse_from_str(&today, "%Y-%m-%d").expect("today parses");
    let tomorrow = (today_date + chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();
    let yesterday = (today_date - chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();

    if driver::visible(&QString::from("settingsPage")) {
        driver::close_settings();
        driver::settle();
    }

    // Open Settings so the provider state is read from the new config file, and make sure Day close
    // starts off for the hidden-entry check.
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("valid")
    });
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    if ai_feature("day_close")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true)
    {
        driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
        wait_until(|| {
            ai_feature("day_close")
                .get("enabled")
                .and_then(Value::as_bool)
                == Some(false)
        });
    }
    let provider_valid = ai_state()
        .pointer("/provider/status")
        .and_then(Value::as_str)
        == Some("valid");
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    driver::close_settings();
    driver::settle();

    // Seed two agenda rows and a generated task for the standup dedupe/check.
    let (review_block, first_source) = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open the day close store");
        let planning = store
            .ensure_page("Day Close Planning")
            .expect("planning page");
        let review = store
            .insert_block(planning, None, "Review the archive PR")
            .expect("review task");
        store
            .set_scheduled(review, Some(&yesterday))
            .expect("schedule review");
        let file = store
            .insert_block(planning, None, "File the expense report")
            .expect("file task");
        store
            .set_scheduled(file, Some(&tomorrow))
            .expect("schedule file");
        let journal = store.ensure_journal_page(&today).expect("today page");
        let generated_root = store
            .insert_block(journal, None, "[ai] Open threads")
            .expect("generated root");
        let generated = store
            .insert_block(journal, None, "Generated agenda secret")
            .expect("generated task");
        store.indent(generated).expect("indent generated task");
        store
            .set_scheduled(generated, Some(&yesterday))
            .expect("schedule generated task");
        let _ = generated_root;
        let scope = lognotes_core::ai::day_close::DayCloseScope::assemble(&store, &today)
            .expect("day close scope");
        let first = scope
            .sources
            .iter()
            .position(|source| source.kind == lognotes_core::ai::day_close::SourceKind::DayBlock)
            .map(|index| format!("b{}", index + 1))
            .expect("a human block on today");
        (review, first)
    };
    let scope = {
        let store = Store::open(root.join("lognotes.db")).expect("open the day close store");
        lognotes_core::ai::day_close::DayCloseScope::assemble(&store, &today)
            .expect("day close scope")
    };
    let review_source = format!(
        "b{}",
        scope
            .sources
            .iter()
            .position(|source| source.block_id == review_block)
            .expect("review source")
            + 1
    );
    let expected_confirm =
        scope.confirm_line(&format!("127.0.0.1:{}", stub.port), "day-close-model");

    // ---- feature off: no button, no /close in help -----------------------------------------
    driver::call_journal(&QString::from("open_page"), &QString::from(&today));
    wait_until(|| driver::row_count() > 1);
    driver::settle();
    let off_button_hidden = !driver::visible(&QString::from("dayCloseButton"))
        && !driver::visible(&QString::from("dayCloseChip"));
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::SLASH, modifier::CTRL);
    driver::wait_ms(500);
    let off_help_has_close = shortcuts_has_close_line();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(400);
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from("/close"));
    driver::settle();
    let off_slash_menu = driver::visible(&QString::from("slashMenu"));
    for _ in 0..6 {
        driver::press_key(0x0100_0003, modifier::NONE);
    }
    driver::settle();
    driver::wait_ms(400);
    shot("ai-10-day-close-off");
    check(
        "with Day close off there is no heading button, no slash entry and no /close help line",
        provider_valid && off_button_hidden && !off_help_has_close && !off_slash_menu,
        format!(
            "provider={provider_valid} button_hidden={off_button_hidden} help={off_help_has_close} slash={off_slash_menu}"
        ),
    );

    // Enable Day close in Settings and confirm the entry points appear.
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });

    // ---- Settings values, and the expanded Day close controls ------------------------------
    let feature = ai_feature("day_close");
    let setting = |key: &str| -> Value {
        feature
            .get("settings")
            .and_then(Value::as_array)
            .and_then(|settings| {
                settings
                    .iter()
                    .find(|setting| setting.get("key").and_then(Value::as_str) == Some(key))
                    .cloned()
            })
            .unwrap_or(Value::Null)
    };
    let budget = setting("budget_kib");
    let schedule_value = setting("schedule");
    let settings_shape_ok = feature.get("blurb").and_then(Value::as_str)
        == Some(
            "Closes a day into what moved, what is blocked, decisions and what tomorrow starts with.",
        )
        && feature.get("leaves_the_machine").and_then(Value::as_str)
            == Some(
                "the day's blocks, plus its open scheduled tasks (due or overdue on that day).",
            )
        && feature.get("default_model_hint").and_then(Value::as_str)
            == Some("A quick model is enough for one day.")
        && budget.get("label").and_then(Value::as_str) == Some("Input budget")
        && budget.get("unit").and_then(Value::as_str) == Some("KiB")
        && budget.get("value") == Some(&json!(24))
        && budget.get("min").and_then(Value::as_f64) == Some(4.0)
        && budget.get("max").and_then(Value::as_f64) == Some(128.0)
        && budget.get("step").and_then(Value::as_f64) == Some(4.0)
        && budget.get("description").and_then(Value::as_str)
            == Some("Largest scope sent to the model. Above it the close stops and sends nothing.")
        && setting("moved").get("value") == Some(&json!(true))
        && setting("blocked").get("value") == Some(&json!(true))
        && setting("decisions").get("value") == Some(&json!(true))
        && setting("tomorrow").get("value") == Some(&json!(true))
        && setting("max_items").get("label").and_then(Value::as_str) == Some("Items per section")
        && setting("max_items").get("value") == Some(&json!(5))
        && setting("max_items").get("min").and_then(Value::as_f64) == Some(1.0)
        && setting("max_items").get("max").and_then(Value::as_f64) == Some(20.0)
        && setting("max_items").get("step").and_then(Value::as_f64) == Some(1.0)
        && setting("max_items")
            .get("description")
            .and_then(Value::as_str)
            == Some("Most lines the model may return in each section.")
        && setting("standup").get("label").and_then(Value::as_str) == Some("Copy standup button")
        && setting("standup").get("value") == Some(&json!(true))
        && setting("standup")
            .get("description")
            .and_then(Value::as_str)
            == Some("Offer Copy standup in the sheet and on the written close.")
        && schedule_value.get("value")
            == Some(&json!({"mode": "manual", "day": "mon", "time": "18:30"}))
        && feature.pointer("/schedule/summary").and_then(Value::as_str)
            == Some("Runs only when you start it.");
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSettings_day_close"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 650.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiSetting_day_close_budget_kib_inc")));
    let expanded_controls = driver::visible(&QString::from("aiSetting_day_close_budget_kib_inc"))
        && driver::visible(&QString::from("aiSetting_day_close_moved_control"))
        && driver::visible(&QString::from("aiSetting_day_close_blocked_control"))
        && driver::visible(&QString::from("aiSetting_day_close_decisions_control"))
        && driver::visible(&QString::from("aiSetting_day_close_tomorrow_control"))
        && driver::visible(&QString::from("aiSetting_day_close_max_items_inc"))
        && driver::visible(&QString::from("aiSetting_day_close_standup_control"))
        && driver::visible(&QString::from("aiScheduleTime_day_close"));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 650.0);
    driver::settle();
    driver::click_named(&QString::from("aiSetting_day_close_budget_kib_inc"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .pointer("/settings")
            .and_then(Value::as_array)
            .and_then(|settings| {
                settings
                    .iter()
                    .find(|s| s.get("key").and_then(Value::as_str) == Some("budget_kib"))
                    .and_then(|s| s.get("value"))
                    .and_then(Value::as_u64)
            })
            == Some(28)
    });
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSettings_day_close"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 650.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiSetting_day_close_budget_kib_inc")));
    let budget_after_reopen = ai_feature("day_close")
        .pointer("/settings")
        .and_then(Value::as_array)
        .and_then(|settings| {
            settings
                .iter()
                .find(|s| s.get("key").and_then(Value::as_str) == Some("budget_kib"))
                .and_then(|s| s.get("value"))
                .and_then(Value::as_u64)
        })
        == Some(28);
    driver::click_named(&QString::from("aiSetting_day_close_budget_kib_dec"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .pointer("/settings")
            .and_then(Value::as_array)
            .and_then(|settings| {
                settings
                    .iter()
                    .find(|s| s.get("key").and_then(Value::as_str) == Some("budget_kib"))
                    .and_then(|s| s.get("value"))
                    .and_then(Value::as_u64)
            })
            == Some(24)
    });
    let budget_final = ai_feature("day_close")
        .pointer("/settings")
        .and_then(Value::as_array)
        .and_then(|settings| {
            settings
                .iter()
                .find(|s| s.get("key").and_then(Value::as_str) == Some("budget_kib"))
                .and_then(|s| s.get("value"))
                .and_then(Value::as_u64)
        })
        == Some(24);
    shot("ai-11-day-close-settings");
    check(
        "the expanded Day close settings render every schema control and values persist",
        settings_shape_ok && expanded_controls && budget_after_reopen && budget_final,
        format!(
            "shape={settings_shape_ok} controls={expanded_controls} reopened={budget_after_reopen} final={budget_final}"
        ),
    );

    // ---- manual /close, confirm, result, partial notice, standup copy, accept, undo ------------
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    driver::close_settings();
    driver::settle();
    // ---- scheduled daily run: pending behind the strip, purge modal, accept from pending ----
    // A time two minutes ahead makes the latest due period deterministic: normally yesterday;
    // in the last two minutes of the day it is today.
    let now_local = chrono::Local::now();
    let schedule_time = (now_local + chrono::Duration::minutes(2))
        .format("%H:%M")
        .to_string();
    let now_hm = now_local.format("%H:%M").to_string();
    let scheduled_day = if schedule_time > now_hm {
        yesterday.clone()
    } else {
        today.clone()
    };
    {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let _ = lognotes_core::ai::day_close::DayCloseScope::assemble(&store, &scheduled_day)
            .expect("scheduled scope");
    }
    let scheduled_source = "b1".to_string();
    let time_setting = format!(r#"["ai.feature.day_close.schedule.time","{schedule_time}"]"#);
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(time_setting.as_str()),
    );
    wait_until(|| {
        ai_feature("day_close")
            .pointer("/settings")
            .and_then(Value::as_array)
            .is_some_and(|settings| {
                settings.iter().any(|setting| {
                    setting.get("key").and_then(Value::as_str) == Some("schedule")
                        && setting.pointer("/value/time").and_then(Value::as_str)
                            == Some(schedule_time.as_str())
                })
            })
    });
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.schedule.mode","daily"]"#),
    );
    let expected_daily_summary = format!("Runs daily at {schedule_time} and sends without asking.");
    wait_until(|| {
        ai_feature("day_close")
            .pointer("/schedule/summary")
            .and_then(Value::as_str)
            == Some(expected_daily_summary.as_str())
    });
    let daily_summary = ai_feature("day_close")
        .pointer("/schedule/summary")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let scheduled_reply = format!(
        r#"{{"moved":[{{"text":"Scheduled close line","citations":["{scheduled_source}"]}}],"blocked":[],"decisions":[],"tomorrow":[]}}"#
    );
    let _ = stub.request_count();

    // A scheduled run whose provider request is in flight when the feature or the master switch
    // turns off must discard its late result and leave no pending close behind.
    stub.push(&scheduled_reply);
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    let late_feature_seen = stub.wait_for_request(std::time::Duration::from_secs(5));
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.enabled","false"]"#),
    );
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(false)
    });
    driver::wait_ms(900);
    driver::settle();
    let late_feature_requests = usize::from(late_feature_seen) + stub.request_count();
    let late_feature_clean = ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
        && Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                let pending_clean = store
                    .ai_pending_runs()
                    .ok()?
                    .iter()
                    .all(|pending| pending.feature != "day_close");
                let rows = store.ai_run_log().ok()?;
                let rows_clean = rows.iter().all(|row| {
                    !(row.feature == "day_close"
                        && row.period == scheduled_day
                        && row.accepted_at.is_none())
                });
                Some(pending_clean && rows_clean)
            })
            .unwrap_or(false);
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.enabled","true"]"#),
    );
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });
    driver::settle();

    stub.push(&scheduled_reply);
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    let late_master_seen = stub.wait_for_request(std::time::Duration::from_secs(5));
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.enabled","false"]"#),
    );
    wait_until(|| ai_state().get("enabled").and_then(Value::as_bool) == Some(false));
    driver::wait_ms(900);
    driver::settle();
    let late_master_requests = usize::from(late_master_seen) + stub.request_count();
    let late_master_clean = ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
        && Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                let rows = store.ai_run_log().ok()?;
                Some(rows.iter().all(|row| {
                    !(row.feature == "day_close"
                        && row.period == scheduled_day
                        && row.accepted_at.is_none())
                }))
            })
            .unwrap_or(false);
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.enabled","true"]"#),
    );
    wait_until(|| {
        ai_state().get("enabled").and_then(Value::as_bool) == Some(true)
            && ai_state()
                .pointer("/provider/status")
                .and_then(Value::as_str)
                == Some("valid")
    });
    driver::settle();
    check(
        "a scheduled run finishing after feature or master off leaves no pending close",
        late_feature_requests == 1
            && late_master_requests == 1
            && late_feature_clean
            && late_master_clean,
        format!(
            "feature_req={late_feature_requests} feature_clean={late_feature_clean} master_req={late_master_requests} master_clean={late_master_clean}"
        ),
    );

    stub.push(&scheduled_reply);
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    let pending_entry = ai_state()
        .get("pending_runs")
        .and_then(Value::as_array)
        .and_then(|runs| runs.first())
        .cloned()
        .unwrap_or(Value::Null);
    let pending_label = pending_entry
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let pending_badge = ai_feature("day_close")
        .get("badge_count")
        .and_then(Value::as_u64)
        == Some(1);
    let no_auto_sheet = !driver::visible(&QString::from("aiTreeList"))
        && !driver::visible(&QString::from("aiConfirmLine"));
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiPendingStrip")));
    let strip_text = driver::named_text(&QString::from("aiPendingStripLabel"), 0).to_string();
    // Turning Day close off with a pending close shows the shared purge modal; Cancel keeps it.
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    let purge_body = driver::named_text(&QString::from("aiPurgeBody"), 0).to_string();
    driver::click_named(&QString::from("aiPurgeCancel"), 0);
    driver::settle();
    let kept_after_cancel = ai_feature("day_close")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true);
    // Confirm purge: pending deleted and feature off.
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    driver::click_named(&QString::from("aiPurgeConfirm"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(false)
            && ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
    });
    let purged_row = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "day_close" && row.outcome == lognotes_core::RunOutcome::Purged
            })
        })
        .is_some();
    let purged_hidden = !driver::visible(&QString::from("aiPendingStrip"));
    // Re-enable Day close; the purged slot reopens and prepares a new pending close.
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    driver::close_settings();
    driver::settle();
    stub.push(&scheduled_reply);
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    let no_auto_sheet_2 = !driver::visible(&QString::from("aiTreeList"));
    driver::click_named(&QString::from("aiPendingStrip"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let pending_sheet_title = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(0));
    driver::settle();
    let scheduled_roots = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| lognotes_core::ai::day_close::close_roots(&store, &scheduled_day).ok())
        .unwrap_or_default();
    let scheduled_accepted = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "day_close"
                    && row.period == scheduled_day
                    && row.accepted_at.is_some()
                    && row.complete == Some(true)
            })
        })
        .is_some();
    shot("ai-18-day-close-scheduled");
    check(
        "scheduled runs prepare a pending close behind the strip, purge with the modal, and accept on click",
        pending_label == format!("Day close · {}", short_date_label(&scheduled_day))
            && pending_badge
            && no_auto_sheet
            && strip_text == "AI · Day close is ready to review"
            && purge_body
                == "1 unreviewed result from Day close will be deleted. Your notes, accepted results and run history stay."
            && kept_after_cancel
            && purged_row
            && purged_hidden
            && daily_summary == format!("Runs daily at {schedule_time} and sends without asking.")
            && no_auto_sheet_2
            && pending_sheet_title == day_close_title(&scheduled_day)
            && scheduled_roots.len() == 1
            && scheduled_accepted,
        format!(
            "label={pending_label:?} badge={pending_badge} auto={no_auto_sheet} strip={strip_text:?} purge={purge_body:?} kept={kept_after_cancel} purged={purged_row} hidden={purged_hidden} summary={daily_summary:?} auto2={no_auto_sheet_2} title={pending_sheet_title:?} roots={scheduled_roots:?} accepted={scheduled_accepted}"
        ),
    );

    // Copy standup from the written close root, using that root's own day (an older day than today).
    let scheduled_date =
        chrono::NaiveDate::parse_from_str(&scheduled_day, "%Y-%m-%d").expect("scheduled date");
    let scheduled_morning = (scheduled_date + chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();
    driver::call_journal(&QString::from("open_page"), &QString::from(&scheduled_day));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == scheduled_day
    });
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseCopyStandup")));
    let root_copy_name = driver::accessible(
        &QString::from("dayCloseCopyStandup"),
        0,
        &QString::from("name"),
    )
    .to_string();
    driver::click_named(&QString::from("dayCloseCopyStandup"), 0);
    let expected_root_note = format!(
        "Copied standup for the morning of {scheduled_morning} (day closed: {scheduled_day})."
    );
    wait_until(|| {
        driver::journal_property(&QString::from("note")).to_string() == expected_root_note
    });
    let root_clipboard = driver::clipboard_text().to_string();
    let root_note = driver::journal_property(&QString::from("note")).to_string();
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.standup","false"]"#),
    );
    wait_until(|| {
        ai_feature("day_close")
            .pointer("/settings")
            .and_then(Value::as_array)
            .is_some_and(|settings| {
                settings.iter().any(|setting| {
                    setting.get("key").and_then(Value::as_str) == Some("standup")
                        && setting.get("value").and_then(Value::as_bool) == Some(false)
                })
            })
    });
    driver::settle();
    wait_until(|| !driver::visible(&QString::from("dayCloseCopyStandup")));
    let root_hidden_without_standup = !driver::visible(&QString::from("dayCloseCopyStandup"));
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.standup","true"]"#),
    );
    wait_until(|| {
        ai_feature("day_close")
            .pointer("/settings")
            .and_then(Value::as_array)
            .is_some_and(|settings| {
                settings.iter().any(|setting| {
                    setting.get("key").and_then(Value::as_str) == Some("standup")
                        && setting.get("value").and_then(Value::as_bool) == Some(true)
                })
            })
    });
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseCopyStandup")));
    let root_shown_with_standup = driver::visible(&QString::from("dayCloseCopyStandup"));
    shot("ai-18b-day-close-root-standup");
    check(
        "Copy standup on a written root uses that root's day and hides when the setting is off",
        root_copy_name == format!("Copy standup for {scheduled_morning}")
            && root_clipboard.starts_with("Yesterday: Scheduled close line\nToday: ")
            && root_note == expected_root_note
            && root_hidden_without_standup
            && root_shown_with_standup,
        format!(
            "name={root_copy_name:?} clipboard={root_clipboard:?} note={root_note:?} expected={expected_root_note:?} hidden={root_hidden_without_standup} shown={root_shown_with_standup}"
        ),
    );
    let _ = stub.request_count();
    if scheduled_day == today {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        for root in lognotes_core::ai::day_close::close_roots(&store, &today).expect("today roots")
        {
            store.delete_block(root).expect("clear scheduled close");
        }
    }

    driver::call_journal(&QString::from("open_page"), &QString::from(&today));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == today
            && driver::row_count() > 1
    });
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    let entry_point_visible = driver::visible(&QString::from("dayCloseButton"));

    // Master switch off, and a provider config that goes missing, both hide the entry points.
    let config_path = root.join("lognotes-ai.json");
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.enabled","false"]"#),
    );
    wait_until(|| ai_state().get("enabled").and_then(Value::as_bool) == Some(false));
    driver::settle();
    let master_off_hidden = !driver::visible(&QString::from("dayCloseButton"))
        && !driver::visible(&QString::from("dayCloseChip"));
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::SLASH, modifier::CTRL);
    driver::wait_ms(400);
    let master_off_help_hidden = !shortcuts_has_close_line();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(300);
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.enabled","true"]"#),
    );
    wait_until(|| {
        ai_state().get("enabled").and_then(Value::as_bool) == Some(true)
            && ai_state()
                .pointer("/provider/status")
                .and_then(Value::as_str)
                == Some("valid")
    });
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    driver::settle();
    let master_restored = driver::visible(&QString::from("dayCloseButton"));
    let hidden_config = root.join("lognotes-ai.json.provider-hidden");
    std::fs::rename(&config_path, &hidden_config).expect("hide the provider config");
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.confirm_before_send","true"]"#),
    );
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("missing")
    });
    driver::settle();
    let provider_missing_hidden = !driver::visible(&QString::from("dayCloseButton"))
        && !driver::visible(&QString::from("dayCloseChip"));
    std::fs::rename(&hidden_config, &config_path).expect("restore the provider config");
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.confirm_before_send","true"]"#),
    );
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("valid")
    });
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    driver::settle();
    let provider_restored = driver::visible(&QString::from("dayCloseButton"));
    check(
        "master off and a missing provider hide the button, chip and help line, then restore them",
        entry_point_visible
            && master_off_hidden
            && master_off_help_hidden
            && master_restored
            && provider_missing_hidden
            && provider_restored,
        format!(
            "before={entry_point_visible} master_off={master_off_hidden} master_help={master_off_help_hidden} master_back={master_restored} provider_missing={provider_missing_hidden} provider_back={provider_restored}"
        ),
    );

    // The journal column's day heading is the other button entry point.
    driver::click_named(&QString::from("journalButton"), 0);
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "journal");
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    let journal_button = driver::visible(&QString::from("dayCloseButton"));
    let journal_name =
        driver::accessible(&QString::from("dayCloseButton"), 0, &QString::from("name")).to_string();
    let journal_description = driver::accessible(
        &QString::from("dayCloseButton"),
        0,
        &QString::from("description"),
    )
    .to_string();
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "aiConfirmCancel");
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "dayCloseButton");
    driver::settle();
    let journal_heading_focus = driver::focus_name().to_string();
    check(
        "the journal column day heading offers Close the day and returns focus after Cancel",
        journal_button
            && journal_name == format!("Close the day for {}", long_date_label(&today))
            && journal_description == "With AI. Drafts the day's close; same as /close."
            && journal_heading_focus == "dayCloseButton",
        format!(
            "button={journal_button} name={journal_name:?} desc={journal_description:?} focus={journal_heading_focus:?}"
        ),
    );

    driver::call_journal(&QString::from("open_page"), &QString::from(&today));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == today
            && driver::row_count() > 1
    });
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    let heading_button = driver::visible(&QString::from("dayCloseButton"));
    let heading_name =
        driver::accessible(&QString::from("dayCloseButton"), 0, &QString::from("name")).to_string();
    let heading_description = driver::accessible(
        &QString::from("dayCloseButton"),
        0,
        &QString::from("description"),
    )
    .to_string();
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::SLASH, modifier::CTRL);
    driver::wait_ms(500);
    let on_help_has_close = shortcuts_has_close_line();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(400);
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from("/close"));
    driver::settle();
    wait_until(|| driver::visible(&QString::from("slashMenu")));
    let slash_name =
        driver::accessible(&QString::from("slashRow"), 0, &QString::from("name")).to_string();
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "aiConfirmCancel");
    let confirm_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let confirm_title = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    let confirm_focus = driver::focus_name().to_string();
    let confirm_clean = !driver::journal_property(&QString::from("ai_state"))
        .to_string()
        .contains("livetest-secret");
    shot("ai-12-day-close-confirm");
    let rows_before_cancel = Store::open(root.join("lognotes.db"))
        .expect("open store")
        .ai_run_log()
        .expect("run log")
        .len();
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let rows_after_cancel = Store::open(root.join("lognotes.db"))
        .expect("open store")
        .ai_run_log()
        .expect("run log")
        .len();
    let requests_after_cancel = stub.request_count();
    check(
        "with Day close on the button, /close, confirm line and Cancel before any request work",
        heading_button
            && heading_name == format!("Close the day for {}", long_date_label(&today))
            && heading_description == "With AI. Drafts the day's close; same as /close."
            && on_help_has_close
            && slash_name == "Close the day"
            && confirm_line == expected_confirm
            && confirm_title == day_close_title(&today)
            && confirm_focus == "aiConfirmCancel"
            && confirm_clean
            && rows_before_cancel == rows_after_cancel
            && requests_after_cancel == 0,
        format!(
            "button={heading_button} name={heading_name:?} desc={heading_description:?} help={on_help_has_close} slash={slash_name:?} line={confirm_line:?} expected={expected_confirm:?} title={confirm_title:?} focus={confirm_focus:?} clean={confirm_clean} rows={rows_before_cancel}/{rows_after_cancel} req={requests_after_cancel}"
        ),
    );

    let first_reply = format!(
        r#"{{"moved":[{{"text":"Shipped the day close","citations":["{first_source}"]}}],"blocked":[{{"text":"Waiting on infra","citations":["{first_source}"]}}],"decisions":[{{"text":"Keep the standup local","citations":["{first_source}"]}}],"tomorrow":[{{"text":"Review the archive PR","citations":["{review_source}"]}}]}}"#
    );
    stub.push(&first_reply);
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from("/close"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiBusyText")));
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    wait_until(|| {
        matches!(
            driver::focus_name().to_string().as_str(),
            "aiTreeList" | "aiTreeRow"
        )
    });
    let result_sentence = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    let badges: Vec<String> = (0..4)
        .map(|index| driver::named_text(&QString::from("aiTreeBadgeText"), index).to_string())
        .collect();
    let first_citation = driver::named_text(&QString::from("aiTreeCitations"), 0).to_string();
    let count_all = driver::named_text(&QString::from("aiCount"), 0).to_string();
    let copy_label = driver::named_text(&QString::from("aiExtraAction"), 0).to_string();
    let requests_after_double_send = stub.request_count();
    shot("ai-13-day-close-result");
    check(
        "the manual result frame shows the four sections with badges, citations and Copy standup after one Send",
        result_sentence == format!("Drafted the close for {today}.")
            && badges == vec!["Moved", "Blocked", "Decisions", "Tomorrow"]
            && first_citation == format!("[[{today}]]")
            && count_all == "4 of 4 selected"
            && copy_label == "Copy standup"
            && requests_after_double_send == 1,
        format!(
            "sentence={result_sentence:?} badges={badges:?} citation={first_citation:?} count={count_all:?} copy={copy_label:?} requests={requests_after_double_send}"
        ),
    );

    // Uncheck the first (Moved) line: partial notice appears.
    driver::press_key(key::SPACE, modifier::NONE);
    driver::settle();
    let count_partial = driver::named_text(&QString::from("aiCount"), 0).to_string();
    let notice = driver::named_text(&QString::from("aiNoticeText"), 0).to_string();
    check(
        "unchecking a line warns that the close will be partial",
        count_partial == "3 of 4 selected"
            && notice == lognotes_core::ai::day_close::PARTIAL_NOTICE,
        format!("count={count_partial:?} notice={notice:?}"),
    );

    // Copy standup from the sheet: local, checked subset, deduped, generated excluded.
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| driver::visible(&QString::from("aiStatus")));
    let status_text = driver::named_text(&QString::from("aiStatus"), 0).to_string();
    let copied_label = driver::named_text(&QString::from("aiExtraAction"), 0).to_string();
    let clipboard = driver::clipboard_text().to_string();
    let expected_status =
        format!("Copied standup for the morning of {tomorrow} (day closed: {today}).");
    let requests_after_copy = stub.request_count();
    shot("ai-14-day-close-standup");
    driver::wait_ms(2200);
    let copy_reset = driver::named_text(&QString::from("aiExtraAction"), 0).to_string();
    check(
        "Copy standup from the sheet copies the checked subset, dedupes the agenda and makes no request",
        status_text == expected_status
            && copied_label == "Copied"
            && copy_reset == "Copy standup"
            && clipboard.starts_with("Yesterday: none\nToday: ")
            && clipboard.contains("Review the archive PR")
            && clipboard.contains("File the expense report")
            && clipboard.contains("\nBlockers: Waiting on infra")
            && clipboard.matches("Review the archive PR").count() == 1
            && !clipboard.contains("Generated agenda secret")
            && requests_after_copy == 0,
        format!(
            "status={status_text:?} expected={expected_status:?} label={copied_label:?} reset={copy_reset:?} clipboard={clipboard:?} requests={requests_after_copy}"
        ),
    );

    // Accept the subset: one undo step, partial close recorded, heading Closed/Close again.
    let day_blocks_before_accept = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store.journal_page(&today).expect("journal").expect("page");
        store
            .page_blocks_all(page.id)
            .expect("blocks")
            .into_iter()
            .map(|block| {
                (
                    block.id,
                    block.parent_id,
                    block.content,
                    block.marker,
                    block.scheduled_date,
                )
            })
            .collect::<Vec<_>>()
    };
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    wait_until(|| {
        driver::named_text(&QString::from("dayCloseButton"), 0).to_string() == "Close again"
    });
    let closed_chip = driver::visible(&QString::from("dayCloseChip"));
    let closed_label = driver::named_text(&QString::from("dayCloseChipLabel"), 0).to_string();
    let closed_name =
        driver::accessible(&QString::from("dayCloseButton"), 0, &QString::from("name")).to_string();
    let focus_after_accept = driver::focus_name().to_string();
    let (roots_after_accept, section_labels, items, accepted_row) = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .journal_page(&today)
            .expect("journal read")
            .expect("page exists");
        let blocks = store.page_blocks_all(page.id).expect("blocks");
        let roots = lognotes_core::ai::day_close::close_roots(&store, &today).expect("roots");
        let root = roots.first().copied().unwrap_or(-1);
        let sections: Vec<String> = blocks
            .iter()
            .filter(|b| b.parent_id == Some(root))
            .map(|b| b.content.clone())
            .collect();
        let section_ids: std::collections::HashSet<i64> = blocks
            .iter()
            .filter(|b| b.parent_id == Some(root))
            .map(|b| b.id)
            .collect();
        let items: Vec<(String, String)> = blocks
            .iter()
            .filter(|b| {
                b.parent_id
                    .is_some_and(|parent| section_ids.contains(&parent))
            })
            .map(|b| {
                (
                    b.content.clone(),
                    b.marker.map(Marker::label).unwrap_or("").to_string(),
                )
            })
            .collect();
        let rows = store.ai_run_log().expect("run log");
        let accepted = rows
            .iter()
            .rev()
            .find(|row| {
                row.feature == "day_close" && row.period == today && row.accepted_at.is_some()
            })
            .cloned();
        (roots, sections, items, accepted)
    };
    let mut waited = 0;
    while focus_after_accept != "blockEditor" && waited < 40 {
        driver::wait_ms(100);
        waited += 1;
        if driver::focus_name().to_string() == "blockEditor" {
            break;
        }
    }
    let focus_after_accept = driver::focus_name().to_string();
    let accepted_row = accepted_row.expect("accepted run row");
    let partial_stored = roots_after_accept.len() == 1
        && section_labels == vec!["Blocked", "Decisions", "Tomorrow"]
        && items.iter().all(|(_, marker)| marker.is_empty())
        && items
            .iter()
            .any(|(text, _)| text == &format!("Waiting on infra [[{today}]]"))
        && items
            .iter()
            .any(|(text, _)| text == "Review the archive PR [[Day Close Planning]]")
        && accepted_row.complete == Some(false)
        && accepted_row.source_hash.is_some()
        && accepted_row.output_hash.is_some()
        && accepted_row.billed
        && accepted_row.outcome == lognotes_core::RunOutcome::Success;
    shot("ai-15-day-close-written");
    check(
        "Accept writes the checked subset, records a partial close, and returns focus to the opener",
        closed_chip
            && closed_label == "Closed"
            && closed_name == format!("Close the day again for {}", long_date_label(&today))
            && focus_after_accept == "blockEditor"
            && partial_stored,
        format!(
            "chip={closed_chip} label={closed_label:?} name={closed_name:?} focus={focus_after_accept:?} roots={roots_after_accept:?} sections={section_labels:?} items={items:?} accepted={accepted_row:?}"
        ),
    );

    // One undo removes the close root; redo restores it; human block untouched.
    driver::press_key(key::Z, modifier::CTRL);
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| lognotes_core::ai::day_close::close_roots(&store, &today).ok())
            .is_some_and(|roots| roots.is_empty())
    });
    driver::settle();
    let undone_button = driver::named_text(&QString::from("dayCloseButton"), 0).to_string();
    let blocks_after_undo = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store.journal_page(&today).ok().flatten()?;
            Some(
                store
                    .page_blocks_all(page.id)
                    .ok()?
                    .into_iter()
                    .map(|block| {
                        (
                            block.id,
                            block.parent_id,
                            block.content,
                            block.marker,
                            block.scheduled_date,
                        )
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .unwrap_or_default();
    let human_identical = blocks_after_undo == day_blocks_before_accept;
    driver::press_key(key::Z, modifier::CTRL | modifier::SHIFT);
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| lognotes_core::ai::day_close::close_roots(&store, &today).ok())
            .is_some_and(|roots| roots.len() == 1)
    });
    driver::settle();
    check(
        "one undo removes the accepted close, redo restores it, and the human blocks are byte-identical",
        undone_button == "Close the day" && human_identical,
        format!("button={undone_button:?} identical={human_identical}"),
    );

    // ---- hand-edited close warning and the two-step replace confirmation -------------------
    let close_line_id = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store.journal_page(&today).expect("journal").expect("page");
        let blocks = store.page_blocks_all(page.id).expect("blocks");
        blocks
            .into_iter()
            .find(|b| b.content.starts_with("Waiting on infra"))
            .map(|b| b.id)
    };
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let line = close_line_id.expect("close line");
        store
            .update_content(
                line,
                &format!("Waiting on infra (edited by hand) [[{today}]]"),
            )
            .expect("hand edit");
    }
    let second_reply = format!(
        r#"{{"moved":[{{"text":"Replacement moved line","citations":["{first_source}"]}}],"blocked":[],"decisions":[],"tomorrow":[]}}"#
    );
    stub.push(&second_reply);
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from("/close"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let warning = driver::named_text(&QString::from("aiWarningText"), 0).to_string();
    let expected_warning = format!(
        "The existing close on {today} was edited by hand; replacing it loses those edits."
    );
    wait_until(|| {
        matches!(
            driver::focus_name().to_string().as_str(),
            "aiTreeList" | "aiTreeRow"
        )
    });
    let roots_before_enter = lognotes_core::ai::day_close::close_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &today,
    )
    .expect("roots");
    // Two rapid Enters must not bypass the warning: the first only enters the confirm state,
    // moves focus to Cancel, and the second cancels the confirm rather than replacing.
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    let still_after_enter = driver::visible(&QString::from("aiTreeList"));
    let enter_label = driver::named_text(&QString::from("aiAccept"), 0).to_string();
    let roots_after_enter = lognotes_core::ai::day_close::close_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &today,
    )
    .expect("roots");
    let new_line_after_enter = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store.journal_page(&today).ok().flatten()?;
            let blocks = store.page_blocks_all(page.id).ok()?;
            Some(
                blocks
                    .iter()
                    .any(|b| b.content.starts_with("Replacement moved line")),
            )
        })
        .unwrap_or(false);
    let repeated_enter_safe = still_after_enter
        && enter_label == "Accept"
        && roots_after_enter == roots_before_enter
        && !new_line_after_enter;
    driver::click_named(&QString::from("aiAccept"), 0);
    driver::settle();
    wait_until(|| driver::focus_name().to_string() == "aiCancel");
    let replace_label = driver::named_text(&QString::from("aiAccept"), 0).to_string();
    let replace_focus = driver::focus_name().to_string();
    let replace_extra_hidden = !driver::visible(&QString::from("aiExtraAction"));
    let cancel_label = driver::named_text(&QString::from("aiCancel"), 0).to_string();
    let still_open = driver::visible(&QString::from("aiTreeList"));
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiAccept")));
    let back_to_result = driver::visible(&QString::from("aiTreeList"))
        && driver::named_text(&QString::from("aiAccept"), 0).to_string() == "Accept"
        && driver::visible(&QString::from("aiExtraAction"));
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiAccept"), 0).to_string() == "Replace the close"
    });
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let replaced_roots = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| lognotes_core::ai::day_close::close_roots(&store, &today).ok())
        .unwrap_or_default();
    let replaced_has_new = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store.journal_page(&today).ok().flatten()?;
            let blocks = store.page_blocks_all(page.id).ok()?;
            Some(
                blocks
                    .iter()
                    .any(|b| b.content.starts_with("Replacement moved line")),
            )
        })
        .unwrap_or(false);
    let _ = stub.request_count();
    shot("ai-16-day-close-replace");
    check(
        "a hand-edited close warns and needs the Replace the close confirmation",
        warning == expected_warning
            && repeated_enter_safe
            && still_open
            && replace_label == "Replace the close"
            && replace_focus == "aiCancel"
            && cancel_label == "Cancel"
            && replace_extra_hidden
            && back_to_result
            && replaced_roots.len() == 1
            && replaced_has_new,
        format!(
            "warning={warning:?} expected={expected_warning:?} repeated_enter={repeated_enter_safe} open={still_open} label={replace_label:?} focus={replace_focus:?} cancel={cancel_label:?} extra_hidden={replace_extra_hidden} back={back_to_result} roots={replaced_roots:?} new={replaced_has_new}"
        ),
    );

    let read_page = |name: &str| -> Vec<lognotes_core::BlockRow> {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                let page = store.page_by_name(name).ok().flatten()?;
                store.page_blocks_all(page.id).ok()
            })
            .unwrap_or_default()
    };

    // ---- named pages never offer /close and never rewrite the typed token ------------------
    let named_page = "Close Named Page";
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store.ensure_page(named_page).expect("named page");
        store
            .insert_block(page, None, "named page block")
            .expect("named block");
    }
    driver::call_journal(&QString::from("open_page"), &QString::from(named_page));
    wait_until(|| driver::journal_property(&QString::from("page_name")).to_string() == named_page);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    driver::click_block(0);
    wait_until(|| driver::focus_name().to_string() == "blockEditor");
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from("/"));
    driver::settle();
    wait_until(|| driver::visible(&QString::from("slashMenu")));
    let named_slash_has_close = slash_menu_offers_close();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    driver::press_key(0x0100_0003, modifier::NONE);
    driver::settle();
    let named_after_slash = read_page(named_page);
    driver::type_text(&QString::from("/close"));
    driver::settle();
    let named_close_menu = driver::visible(&QString::from("slashMenu"));
    let named_close_offered = slash_menu_offers_close();
    for _ in 0..6 {
        driver::press_key(0x0100_0003, modifier::NONE);
    }
    driver::settle();
    let named_after_close = read_page(named_page);
    check(
        "named pages neither offer Close the day nor strip /close from the block",
        !named_slash_has_close
            && named_after_slash.len() == 1
            && named_after_slash[0].content == "named page block"
            && !named_close_menu
            && !named_close_offered
            && named_after_close.len() == 1
            && named_after_close[0].content == "named page block",
        format!(
            "slash_close={named_slash_has_close} after_slash={:?} menu={named_close_menu} offered={named_close_offered} after_close={:?}",
            named_after_slash
                .iter()
                .map(|b| b.content.as_str())
                .collect::<Vec<_>>(),
            named_after_close
                .iter()
                .map(|b| b.content.as_str())
                .collect::<Vec<_>>()
        ),
    );

    // ---- provider failures leave the day unchanged; malformed raw is copyable ---------------
    let failure_day = "2020-02-01";
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store.ensure_journal_page(failure_day).expect("failure day");
        store
            .insert_block(page, None, "failure source")
            .expect("failure block");
    }
    driver::call_journal(&QString::from("open_page"), &QString::from(failure_day));
    wait_until(|| driver::journal_property(&QString::from("page_name")).to_string() == failure_day);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    stub.push_http(401, r#"{"error":"bad key"}"#);
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let unauthorized_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let unauthorized_copy_hidden = !driver::visible(&QString::from("aiCopy"));
    let unauthorized_requests = stub.request_count();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();

    stub.push("not json");
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let malformed_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let malformed_raw = driver::named_text(&QString::from("aiRaw"), 0).to_string();
    driver::click_named(&QString::from("aiCopy"), 0);
    wait_until(|| driver::named_text(&QString::from("aiCopy"), 0).to_string() == "Copied");
    let malformed_clipboard = driver::clipboard_text().to_string();
    let malformed_requests = stub.request_count();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();

    stub.push_close();
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let network_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let network_requests = stub.request_count();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    let failure_rows = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let rows = store.ai_run_log().ok()?;
            Some(
                rows.iter()
                    .filter(|row| {
                        row.feature == "day_close"
                            && row.period == failure_day
                            && row.outcome == lognotes_core::RunOutcome::Failure
                            && row.billed
                            && row.accepted_at.is_none()
                            && row.source_hash.is_some()
                    })
                    .count(),
            )
        })
        .unwrap_or(0);
    check(
        "401, malformed and dropped replies leave the day unchanged and log one failure row each",
        unauthorized_text == "the model refused the credentials (401): bad key"
            && unauthorized_copy_hidden
            && unauthorized_requests == 1
            && malformed_text.contains("something unreadable")
            && malformed_raw == "not json"
            && malformed_clipboard == "not json"
            && malformed_requests == 1
            && network_text.starts_with("could not reach the model")
            && network_requests == 1
            && failure_rows == 3,
        format!(
            "unauthorized={unauthorized_text:?} copy_hidden={unauthorized_copy_hidden} req={unauthorized_requests} malformed={malformed_text:?} raw={malformed_raw:?} clipboard={malformed_clipboard:?} malformed_req={malformed_requests} network={network_text:?} network_req={network_requests} failures={failure_rows}"
        ),
    );

    // ---- non-empty reply with no citable lines is empty with billed = true -----------------
    let quiet_day = "2020-02-02";
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store.ensure_journal_page(quiet_day).expect("quiet day");
        store
            .insert_block(page, None, "quiet source")
            .expect("quiet block");
    }
    driver::call_journal(&QString::from("open_page"), &QString::from(quiet_day));
    wait_until(|| driver::journal_property(&QString::from("page_name")).to_string() == quiet_day);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    stub.push(r#"{"moved":[{"text":"Ghost","citations":["b99"]}],"blocked":[],"decisions":[],"tomorrow":[]}"#);
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiSentence"), 0)
            .to_string()
            .starts_with("Nothing to close on 2020-02-02")
    });
    let quiet_sentence = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    let quiet_no_body = !driver::visible(&QString::from("aiTreeList"))
        && !driver::visible(&QString::from("aiAccept"))
        && driver::visible(&QString::from("aiResultClose"));
    let quiet_requests = stub.request_count();
    let quiet_row = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store
                .ai_run_log()
                .ok()?
                .into_iter()
                .rev()
                .find(|row| row.feature == "day_close" && row.period == quiet_day)
        });
    let quiet_run = quiet_row.as_ref().is_some_and(|row| {
        row.outcome == lognotes_core::RunOutcome::Empty
            && row.billed
            && row.source_hash.is_some()
            && row.accepted_at.is_none()
    });
    driver::click_named(&QString::from("aiResultClose"), 0);
    driver::settle();
    check(
        "a non-empty reply with no citable lines is empty and billed without writing",
        quiet_sentence
            == "Nothing to close on 2020-02-02: none of the drafted lines could be kept."
            && quiet_no_body
            && quiet_requests == 1
            && quiet_run
            && lognotes_core::ai::day_close::close_roots(
                &Store::open(root.join("lognotes.db")).expect("open store"),
                quiet_day,
            )
            .expect("roots")
            .is_empty(),
        format!(
            "sentence={quiet_sentence:?} no_body={quiet_no_body} req={quiet_requests} row={quiet_row:?}"
        ),
    );

    // ---- section off and standup off: partial acceptance and no Copy standup ---------------
    let section_day = "2020-02-03";
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store.ensure_journal_page(section_day).expect("section day");
        store
            .insert_block(page, None, "section source")
            .expect("section block");
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.decisions","false"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.standup","false"]"#),
    );
    wait_until(|| {
        ai_feature("day_close")
            .get("settings")
            .and_then(Value::as_array)
            .is_some_and(|settings| {
                let decisions_off = settings.iter().any(|setting| {
                    setting.get("key").and_then(Value::as_str) == Some("decisions")
                        && setting.get("value").and_then(Value::as_bool) == Some(false)
                });
                let standup_off = settings.iter().any(|setting| {
                    setting.get("key").and_then(Value::as_str) == Some("standup")
                        && setting.get("value").and_then(Value::as_bool) == Some(false)
                });
                decisions_off && standup_off
            })
    });
    driver::call_journal(&QString::from("open_page"), &QString::from(section_day));
    wait_until(|| driver::journal_property(&QString::from("page_name")).to_string() == section_day);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    stub.push(
        r#"{"moved":[{"text":"Section moved","citations":["b1"]}],"blocked":[{"text":"Section blocked","citations":["b1"]}],"decisions":[{"text":"Section decision","citations":["b1"]}],"tomorrow":[]}"#,
    );
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiNoticeText")));
    let section_notice = driver::named_text(&QString::from("aiNoticeText"), 0).to_string();
    let section_no_copy = !driver::visible(&QString::from("aiExtraAction"));
    let section_requests = stub.request_count();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| lognotes_core::ai::day_close::close_roots(&store, section_day).ok())
            .is_some_and(|roots| roots.len() == 1)
    });
    driver::settle();
    let section_roots = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| lognotes_core::ai::day_close::close_roots(&store, section_day).ok())
        .unwrap_or_default();
    let section_blocks = read_page(section_day);
    let section_root = section_roots.first().copied();
    let section_labels: Vec<String> = section_blocks
        .iter()
        .filter(|block| block.parent_id == section_root)
        .map(|block| block.content.clone())
        .collect();
    let section_row = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "day_close" && row.period == section_day && row.accepted_at.is_some()
            })
        });
    let section_accepted = section_row.as_ref().is_some_and(|row| {
        row.complete == Some(false)
            && row.source_hash.is_some()
            && row.output_hash.is_some()
            && row.accepted_at.is_some()
            && row.outcome == lognotes_core::RunOutcome::Success
    });
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.decisions","true"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.standup","true"]"#),
    );
    wait_until(|| {
        ai_feature("day_close")
            .get("settings")
            .and_then(Value::as_array)
            .is_some_and(|settings| {
                let decisions_on = settings.iter().any(|setting| {
                    setting.get("key").and_then(Value::as_str) == Some("decisions")
                        && setting.get("value").and_then(Value::as_bool) == Some(true)
                });
                let standup_on = settings.iter().any(|setting| {
                    setting.get("key").and_then(Value::as_str) == Some("standup")
                        && setting.get("value").and_then(Value::as_bool) == Some(true)
                });
                decisions_on && standup_on
            })
    });
    check(
        "a section-off accept records complete=false, warns partial, and standup-off hides Copy standup",
        section_notice == lognotes_core::ai::day_close::PARTIAL_NOTICE
            && section_no_copy
            && section_requests == 1
            && section_roots.len() == 1
            && section_labels == vec!["Moved".to_string(), "Blocked".to_string()]
            && section_accepted,
        format!(
            "notice={section_notice:?} no_copy={section_no_copy} req={section_requests} roots={section_roots:?} sections={section_labels:?} row={section_row:?}"
        ),
    );
    let _ = stub.request_count();

    // ---- empty day, over budget and duplicate roots ---------------------------------------
    let empty_day = "2020-01-01";
    driver::call_journal(&QString::from("open_page"), &QString::from(empty_day));
    wait_until(|| driver::journal_property(&QString::from("page_name")).to_string() == empty_day);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiSentence"), 0)
            .to_string()
            .starts_with("Nothing to close on 2020-01-01")
    });
    let empty_sentence = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    let empty_no_body = !driver::visible(&QString::from("aiTreeList"));
    let empty_close_only = driver::visible(&QString::from("aiResultClose"));
    let empty_requests = stub.request_count();
    driver::click_named(&QString::from("aiResultClose"), 0);
    driver::settle();
    wait_until(|| driver::focus_name().to_string() == "dayCloseButton");
    let empty_focus = driver::focus_name().to_string();
    let empty_row = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store
                .ai_run_log()
                .ok()?
                .into_iter()
                .rev()
                .find(|row| row.period == empty_day)
        });
    let empty_run = empty_row.as_ref().is_some_and(|row| {
        row.outcome == lognotes_core::RunOutcome::Empty
            && !row.billed
            && row.source_hash.is_some()
            && row.schedule_period.as_deref() == Some(empty_day)
    });
    // Over-budget day: seed a block over 24 KiB.
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let over = store
            .ensure_journal_page("2020-01-02")
            .expect("over budget day");
        store
            .insert_block(over, None, &"x".repeat(25 * 1024))
            .expect("large block");
    }
    driver::call_journal(&QString::from("open_page"), &QString::from("2020-01-02"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "2020-01-02"
    });
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let budget_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let budget_no_body = !driver::visible(&QString::from("aiTreeList"));
    let budget_requests = stub.request_count();
    let budget_refused = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store
                .ai_run_log()
                .ok()?
                .into_iter()
                .rev()
                .find(|row| row.period == "2020-01-02")
        })
        .is_some_and(|row| {
            row.outcome == lognotes_core::RunOutcome::Refused
                && !row.billed
                && row.accepted_at.is_none()
        });
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    // Duplicate close roots refuse before a provider call.
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let day = store
            .ensure_journal_page("2020-01-03")
            .expect("duplicate day");
        store.insert_block(day, None, "human").expect("human");
        store
            .insert_block(day, None, "[ai] Day close")
            .expect("first close");
        store
            .insert_block(day, None, "[ai] Day close")
            .expect("second close");
    }
    driver::call_journal(&QString::from("open_page"), &QString::from("2020-01-03"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "2020-01-03"
    });
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let duplicate_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let duplicate_requests = stub.request_count();
    let duplicate_roots = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| lognotes_core::ai::day_close::close_roots(&store, "2020-01-03").ok())
        .unwrap_or_default()
        .len();
    let duplicate_refused = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store
                .ai_run_log()
                .ok()?
                .into_iter()
                .rev()
                .find(|row| row.feature == "day_close" && row.period == "2020-01-03")
        })
        .is_some_and(|row| {
            row.outcome == lognotes_core::RunOutcome::Refused
                && !row.billed
                && row.accepted_at.is_none()
        });
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    shot("ai-17-day-close-refusals");
    check(
        "empty, over-budget and duplicate-root days resolve locally with the fixed sentences and no request",
        empty_sentence == "Nothing to close on 2020-01-01: no blocks and no scheduled tasks."
            && empty_no_body
            && empty_close_only
            && empty_requests == 0
            && empty_focus == "dayCloseButton"
            && empty_run
            && budget_text.contains("2020-01-02 is ")
            && budget_text.contains("of blocks")
            && budget_text.contains("over the 24 KiB budget; nothing was sent")
            && budget_text.contains("Raise “Input budget” under Day close in Settings › AI")
            && budget_no_body
            && budget_requests == 0
            && budget_refused
            && duplicate_text
                == "This day has more than one [ai] Day close. Delete the extra ones, then close the day again; nothing was written."
            && duplicate_requests == 0
            && duplicate_roots == 2
            && duplicate_refused,
        format!(
            "empty={empty_sentence:?} no_body={empty_no_body} close_only={empty_close_only} req={empty_requests} focus={empty_focus:?} run={empty_run} budget={budget_text:?} budget_no_body={budget_no_body} budget_req={budget_requests} refused={budget_refused} dup={duplicate_text:?} dup_req={duplicate_requests} roots={duplicate_roots} dup_refused={duplicate_refused}"
        ),
    );

    // Turn Day close off at the end: the entry points disappear.
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(false)
    });
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    driver::close_settings();
    driver::settle();
    driver::call_journal(&QString::from("open_page"), &QString::from(&today));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == today
            && driver::row_count() > 1
    });
    driver::settle();
    let final_button_hidden = !driver::visible(&QString::from("dayCloseButton"))
        && !driver::visible(&QString::from("dayCloseChip"));
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::SLASH, modifier::CTRL);
    driver::wait_ms(500);
    let final_help_hidden = !shortcuts_has_close_line();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(300);
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from("/close"));
    driver::settle();
    let final_slash_hidden =
        !driver::visible(&QString::from("slashMenu")) && !slash_menu_offers_close();
    for _ in 0..6 {
        driver::press_key(0x0100_0003, modifier::NONE);
    }
    driver::settle();
    check(
        "turning Day close off removes the button, chip, slash entry and help line",
        final_button_hidden && final_help_hidden && final_slash_hidden,
        format!(
            "button_hidden={final_button_hidden} help_hidden={final_help_hidden} slash_hidden={final_slash_hidden}"
        ),
    );

    let _ = std::fs::remove_file(&config_path);
    if saved_config.exists() {
        let _ = std::fs::rename(&saved_config, &config_path);
    }
}

fn long_date_label(date: &str) -> String {
    use chrono::Datelike;
    let parsed = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").expect("a date");
    let weekday = match parsed.weekday() {
        chrono::Weekday::Mon => "Monday",
        chrono::Weekday::Tue => "Tuesday",
        chrono::Weekday::Wed => "Wednesday",
        chrono::Weekday::Thu => "Thursday",
        chrono::Weekday::Fri => "Friday",
        chrono::Weekday::Sat => "Saturday",
        chrono::Weekday::Sun => "Sunday",
    };
    let months = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    format!(
        "{weekday}, {} {}, {}",
        months[(parsed.month() - 1) as usize],
        parsed.day(),
        parsed.year()
    )
}

fn short_date_label(date: &str) -> String {
    use chrono::Datelike;
    let parsed = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").expect("a date");
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{} {} {}",
        parsed.day(),
        months[(parsed.month() - 1) as usize],
        parsed.year()
    )
}

fn run_board(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    // Scenario: whiteboard-canvas / A board is its own page / Create a board
    // Scenario: whiteboard-canvas / A board opens on its canvas / Open a board
    // Scenario: whiteboard-canvas / A board opens on its canvas / No view switch
    // Scenario: whiteboard-canvas / The canvas is embedded offline / Bridge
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
    // Scenario: whiteboard-canvas / A board is its own page / Dialog copy
    let copy = driver::named_text(&QString::from("newBoardCopy"), 0).to_string();
    check(
        "the new-board dialog explains cards, not notes in an outline",
        copy == "A board is a canvas. Its cards point at blocks that live on pages and days.",
        format!("copy={copy:?}"),
    );

    // Scenario: whiteboard-canvas / A board is its own page / Empty name refused
    driver::click_named(&QString::from("createNewBoard"), 0);
    wait_until(|| driver::named_text(&QString::from("newBoardMessage"), 0).to_string() != "");
    let empty_message = driver::named_text(&QString::from("newBoardMessage"), 0).to_string();
    check(
        "an empty board name is refused inline and the dialog stays open",
        empty_message == "A board needs a name."
            && driver::visible(&QString::from("boardNameField")),
        format!("message={empty_message:?}"),
    );

    // Scenario: whiteboard-canvas / A board is its own page / Invalid name refused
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

    // Scenario: whiteboard-canvas / A board is its own page / Date refused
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

    // Scenario: whiteboard-canvas / A board is its own page / Existing page refused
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

    // Scenario: whiteboard-canvas / A board is its own page / Existing board opens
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

    // Scenario: whiteboard-canvas / A board is its own page / Create a board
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

    // Scenario: whiteboard-cards / A block card is a read-only canvas reference / Add a block from the picker
    // The native picker searches the graph and asks the canvas to add a second, independent card.
    // Scenario: whiteboard-canvas / A board opens on its canvas / Add a block from the header
    // Scenario: accessibility / The shell controls are in the Tab chain / Block + from the keyboard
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

    // Scenario: whiteboard-cards / A block card is a read-only canvas reference / Duplicate cards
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

    // Scenario: page-lifecycle / Page actions live on the page they change / Header actions
    // Scenario: whiteboard-cards / A block card opens its block / Named page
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
    // Scenario: whiteboard-cards / A card's text comes from a block / Edit on the page
    // Scenario: whiteboard-cards / A block card updates without a document save / Text and marker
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
    // Scenario: whiteboard-canvas / A board opens on its canvas / Open a board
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

    // Scenario: whiteboard-cards / A block card opens its block / Journal day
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

    // Scenario: whiteboard-canvas / The board is one Excalidraw document / Save and reopen
    // Scenario: whiteboard-portability / A board document round-trips within LogNotes / Same graph round trip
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

    // Scenario: whiteboard-canvas / The board follows the window theme and keyboard / Light and dark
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

    // Scenario: page-lifecycle / Page actions live on the page they change / Star from the board header
    // Scenario: page-lifecycle / A board page is renamed and deleted like a named page / Rename a board
    // Scenario: whiteboard-canvas / A board opens on its canvas / Open a board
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
    // Scenario: sidebar-navigation / Board rows carry a type mark / A board carries the type mark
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

    // Scenario: accessibility / Custom controls announce a name and a role / A board row says it is a board
    let board_row_name =
        driver::accessible(&QString::from("sidebarRow"), 0, &QString::from("name")).to_string();
    let page_row_name =
        driver::accessible(&QString::from("sidebarRow"), 1, &QString::from("name")).to_string();
    check(
        "a board row says it is a board and a plain page row does not",
        board_row_name == "Board Test, board" && page_row_name == "Canvas Source",
        format!("board={board_row_name:?} page={page_row_name:?}"),
    );

    // Scenario: sidebar-navigation / Board rows carry a type mark / A board carries the type mark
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
    // Scenario: whiteboard-canvas / A board opens on its canvas / Open a board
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

    // Scenario: page-lifecycle / Page actions live on the page they change / Successful rename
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

fn run_remote_work(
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

    // Scenario: remote-work / A journal day carries a day mode / Mark a day remote
    // Scenario: remote-work / The mode is set from the journal and the day page / From the day page
    // Scenario: remote-work / The journal shows the current quarter / Current quarter
    // Scenario: remote-work / The journal shows the current quarter / Marking updates the summary
    // Scenario: remote-work / The journal shows the current quarter / Not on a page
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
    // Scenario: remote-work / The mode is set from the journal and the day page / No Office control is offered in the journal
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
    // Scenario: remote-work / The mode is set from the journal and the day page / The switch never moves
    // Scenario: remote-work / The mode is set from the journal and the day page / One press flips the day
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
    // Scenario: remote-work / The keyboard toggles the day in view / Toggle announces the result
    // Scenario: remote-work / The keyboard toggles the day in view / Turning a remote day off clears it
    // Scenario: remote-work / The keyboard toggles the day in view / From a block in the journal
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
    // Scenario: remote-work / A journal day carries a day mode / Toggle a day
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
    // Scenario: remote-work / Settings points to the statistics page / Current quarter line
    check(
        "Settings shows the current quarter line, not the history",
        settings_line == settings_line_expected,
        format!("line={settings_line:?} expected={settings_line_expected:?}"),
    );
    // Scenario: remote-work / The keyboard toggles the day in view / Refusal in Settings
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
    // Scenario: remote-work / Settings points to the statistics page / The button opens the statistics page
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
    // Scenario: remote-work / The keyboard toggles the day in view / Refusal on the statistics page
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
    // Scenario: remote-work / The statistics page shows the quarter picture / Escape returns with focus restored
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
    // Scenario: remote-work / The statistics page shows the quarter picture / Hero, forecast and quarters are shown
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
    // Scenario: remote-work / The quarter calendar is planned and toggled from the statistics page / Opening shows today's quarter
    // Scenario: remote-work / The quarter calendar is planned and toggled from the statistics page / The summary reads the payload counts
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
    // Scenario: remote-work / The quarter calendar is planned and toggled from the statistics page / Cells say their mode without colour alone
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
    // Scenario: remote-work / The quarter calendar is planned and toggled from the statistics page / Clicking a future day plans it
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
    // Scenario: remote-work / The quarter calendar is planned and toggled from the statistics page / Clicking today changes the done mode
    let clicked_today = driver::click_named(&QString::from(&today_cell), 0);
    wait_until(|| mode_on(&today) == Some(DayMode::Office));
    driver::settle();
    let today_office_note = note();
    let today_cell_office_name =
        driver::accessible(&QString::from(&today_cell), 0, &QString::from("name")).to_string();

    // The calendar pinned today office; the journal reads it as off, and switching it on and off
    // leaves the day with no saved mode, so the cell goes plain. This is the whole of the two
    // write rules: only the calendar creates explicit office, and the journal can take it away.
    // Scenario: remote-work / The mode is set from the journal and the day page / A day saved as office before reads as off
    // Scenario: remote-work / Two day-mode write rules, each deliberate / The calendar pins office
    // Scenario: remote-work / Two day-mode write rules, each deliberate / The journal unpins office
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
    // Scenario: remote-work / The quarter calendar is planned and toggled from the statistics page / Arrows shift the shown quarter
    // Scenario: remote-work / The quarter calendar is planned and toggled from the statistics page / Current quarter returns from a shifted quarter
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
    // Scenario: remote-work / The quarter calendar is planned and toggled from the statistics page / Arrows move one day and one week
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
    // Scenario: remote-work / The quarter calendar is planned and toggled from the statistics page / Space and Enter toggle the focused cell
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
    // Scenario: remote-work / The quarter calendar is planned and toggled from the statistics page / Home and End go to the month edges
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
    // Scenario: remote-work / The quarter calendar is planned and toggled from the statistics page / PageDown moves three months with the day clamped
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
    // Scenario: remote-work / The quarter calendar is planned and toggled from the statistics page / Ctrl+Shift+R toggles the focused calendar cell
    // Scenario: remote-work / Two day-mode write rules, each deliberate / The shortcut keeps the calendar's rule on the calendar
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
    // Scenario: remote-work / The statistics page shows the quarter picture / Escape returns with focus restored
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
    // Scenario: remote-work / The statistics page shows the quarter picture / Cumulative total is shown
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
    // Scenario: remote-work / The journal shows the current quarter / Future planned days add a planned segment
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

    // Scenario: keyboard-shortcuts / The schedule shortcut needs a current block / Current block without an editor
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

    // Scenario: remote-work / The keyboard toggles the day in view / From the journal without an editor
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
    // Scenario: remote-work / The keyboard toggles the day in view / An empty day announces it will count once written
    // Scenario: remote-work / The keyboard toggles the day in view / From a day page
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
    // Scenario: remote-work / The mode is set from the journal and the day page / An empty day can be marked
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
    // Scenario: remote-work / The mode is set from the journal and the day page / A future day page says planned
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
    // Scenario: markdown-portability / Remote days travel in the Markdown / Export a remote day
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
    // Scenario: remote-work / The keyboard toggles the day in view / From a block in the journal
    // Scenario: remote-work / The keyboard toggles the day in view / From a day page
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
    // Scenario: markdown-portability / Remote days travel in the Markdown / Import a remote day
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

fn run_completion_and_close(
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
    // Scenario: link-authoring / Completion ranking and limit live in core / Recency inside a level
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
    // Scenario: link-authoring / Completion is keyboard and mouse driven / Keyboard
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
    // Scenario: link-authoring / Typing `[[` opens page completion / Filter as you type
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
    // Scenario: link-authoring / Committing inserts a complete link / Esc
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
    // Scenario: link-authoring / Typing `[[` opens page completion / Written days are offered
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
    // Scenario: link-authoring / Typing `#` opens tag completion / Written day as a tag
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
    // Scenario: link-authoring / Typing `#` opens tag completion / Start a tag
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
    // Scenario: link-authoring / Typing `#` opens tag completion / Filter as you type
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
    // Scenario: link-authoring / Committing a tag inserts `#Name` / Choose a tag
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
    // Scenario: link-authoring / Committing a tag inserts `#Name` / Esc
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
    // Scenario: link-authoring / Typing `#` opens tag completion / Only single-token names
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
    // Scenario: link-authoring / Committing a tag inserts `#Name` / A new tag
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
    // Scenario: link-authoring / Completion follows the current graph / New page appears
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
    // Scenario: link-authoring / Committing a tag inserts `#Name` / Empty query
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
    // Scenario: link-authoring / Committing inserts a complete link / Empty query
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
    // Scenario: link-authoring / Completion ranking and limit live in core / More than the limit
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
    // Scenario: link-authoring / Completion ranking and limit live in core / More than the limit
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
    // Scenario: link-authoring / Completion ranking and limit live in core / More than the limit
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
    // Scenario: link-authoring / Typing `[[` opens page completion / No match offers a create row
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
    // Scenario: link-authoring / Typing `[[` opens page completion / No match offers a create row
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
    // Scenario: link-authoring / Typing `#` opens tag completion / Inside code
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
    // Scenario: link-authoring / Typing `[[` opens page completion / Inside code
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
    // Scenario: link-authoring / Typing `#` opens tag completion / Inside code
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
    // Scenario: sidebar-navigation / Creation and date navigation are first-class destinations / Create a page from Ctrl+K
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
    // Scenario: journal-navigation / An unwritten day opens without creating a row / Go to a date from Ctrl+K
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

    // Scenario: sidebar-navigation / Creation and date navigation are first-class destinations / No page-creation control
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

/// A deterministic diagnostics path for the pull-request gate: boot the real window, exercise the
/// startup bindings and the read-only link hover, and fail only on a QML diagnostic. It never types,
/// so an offscreen window that misses activation cannot fail the check; the full scenarios keep
/// their keyboard coverage on pushes to `main` and in the scheduled GUI workflow.
pub fn run_diagnostics() -> ! {
    driver::capture_messages();
    let root = std::env::temp_dir().join("lognotes-livetest-diagnostics");
    let shots = root.join("shots");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&shots).expect("create the diagnostics directory");
    let database = root.join("lognotes.db");
    {
        let mut store = Store::open(&database).expect("seed the diagnostics store");
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let journal = store.ensure_journal_page(&today).expect("today");
        store
            .insert_block(journal, None, "first block")
            .expect("a block");
        store
            .insert_block(journal, None, "see [[My Project]]")
            .expect("the link block");
        store.ensure_page("My Project").expect("the linked page");
    }
    crate::journal::set_database_path(database);

    let _app = QGuiApplication::new();
    let mut engine = QQmlApplicationEngine::new();
    let attached = match engine.as_mut() {
        Some(mut engine) => {
            engine.as_mut().load(&QUrl::from(MAIN_QML));
            driver::wait_ms(900);
            driver::attach(&engine)
        }
        None => false,
    };
    assert!(attached, "the QML window did not load");

    let mut failures = 0u32;
    let mut check = |label: &str, ok: bool, detail: String| {
        println!("{} {label}: {detail}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            failures += 1;
        }
    };
    let shot = |name: &str| {
        let path = shots.join(format!("{name}.png"));
        let saved = driver::save_png(&QString::from(path.to_string_lossy().as_ref()));
        println!(
            "shot {name}: {} ({})",
            if saved { "ok" } else { "FAILED" },
            path.display()
        );
    };

    wait_until(driver::journal_ready);
    driver::settle();
    shot("diagnostics-01-started");

    // The second row is at rest while the first holds the caret: hover its link, which is the path
    // where the read-only view used to assign a cursorShape it does not have.
    let hovered = driver::hover_link(1);
    driver::wait_ms(120);
    shot("diagnostics-02-hovered");
    check(
        "a link in a block at rest takes the pointer",
        hovered,
        "moved the mouse over the link".to_string(),
    );
    check_qml_diagnostics(&mut check);
    println!(
        "{}",
        if failures == 0 {
            format!("all steps passed — screenshots in {}", shots.display())
        } else {
            format!(
                "{failures} step(s) failed — screenshots in {}",
                shots.display()
            )
        }
    );
    std::process::exit(if failures == 0 { 0 } else { 1 });
}

/// A deterministic check of the failed-check warning, disabled Restore and restore refusal. It seeds
/// the persistent marker before launch, so it also proves the startup note and sidebar marker appear
/// without any modal dialog.
pub fn run_backup_warning() -> ! {
    driver::capture_messages();
    let root = std::env::temp_dir().join("lognotes-livetest-warning");
    let shots = root.join("shots");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&shots).expect("create the warning test directory");
    let database = root.join("lognotes.db");
    {
        let mut store = Store::open(&database).expect("seed the warning database");
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let day = store.ensure_journal_page(&today).expect("today");
        store
            .insert_block(day, None, "notes keep working")
            .expect("a block");
    }
    let backups = crate::backup::directory(&database);
    std::fs::create_dir_all(&backups).expect("the backups folder");
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let good_name = format!("lognotes-{today}.db");
    let good = backups.join(&good_name);
    std::fs::copy(&database, &good).expect("a passing daily copy");
    let failed_name = format!("lognotes-{today}T235959.db");
    let failed = backups.join(&failed_name);
    let mut bytes = std::fs::read(&database).expect("the database bytes");
    let start = 100.min(bytes.len().saturating_sub(64));
    for byte in &mut bytes[start..start + 64] {
        *byte ^= 0xFF;
    }
    std::fs::write(&failed, bytes).expect("a damaged backup copy");
    std::fs::write(
        backups.join(crate::backup::CHECK_FAILURE_MARKER),
        format!("{failed_name}\n"),
    )
    .expect("the failure marker");
    std::fs::write(
        backups.join(crate::backup::FAILED_COPIES_FILE),
        format!("{failed_name}\n"),
    )
    .expect("the failed-copies list");
    crate::journal::set_database_path(database);

    let _app = QGuiApplication::new();
    let mut engine = QQmlApplicationEngine::new();
    let attached = match engine.as_mut() {
        Some(mut engine) => {
            engine.as_mut().load(&QUrl::from(MAIN_QML));
            driver::wait_ms(900);
            driver::attach(&engine)
        }
        None => false,
    };
    assert!(attached, "the QML window did not load");

    let mut failures = 0u32;
    let mut check = |label: &str, ok: bool, detail: String| {
        println!("{} {label}: {detail}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            failures += 1;
        }
    };
    let shot = |name: &str| {
        let path = shots.join(format!("{name}.png"));
        let saved = driver::save_png(&QString::from(path.to_string_lossy().as_ref()));
        println!(
            "shot {name}: {} ({})",
            if saved { "ok" } else { "FAILED" },
            path.display()
        );
    };

    wait_until(driver::journal_ready);
    driver::settle();
    // Scenario: note-storage / A failed backup check is shown in Settings and at startup / The warning leaves Settings
    check(
        "a startup note names Settings without a modal dialog",
        note() == "A backup copy failed its check — Settings › Backups.",
        format!("note={:?}", note()),
    );
    check(
        "a marker sits beside the Settings control",
        driver::visible(&QString::from("settingsWarningMarker"))
            && driver::named_text(&QString::from("settingsWarningMarker"), 0)
                .to_string()
                .contains("Backup check failed"),
        driver::named_text(&QString::from("settingsWarningMarker"), 0).to_string(),
    );

    driver::click_named(&QString::from("settingsButton"), 0);
    wait_until(|| driver::visible(&QString::from("backupWarning")));
    driver::settle();
    // Scenario: note-storage / A failed backup check is shown in Settings and at startup / Daily backup fails its check
    // Scenario: note-storage / Backup rows show their kind and state / A copy that failed its check is marked
    check(
        "Settings shows the persistent warning naming the failed copy",
        driver::named_text(&QString::from("backupWarningTitle"), 0).to_string()
            == "A backup copy failed its check"
            && driver::named_text(&QString::from("backupWarningBody"), 0)
                .to_string()
                .contains("Your notes keep working as before.")
            && driver::visible(&QString::from("backupWarningBackUp"))
            && driver::visible(&QString::from("backupWarningOpenFolder")),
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
    shot("warning-01-settings");

    // Scenario: note-storage / Backups are verified before they are trusted / Restore checks before touching live files
    // Scenario: note-storage / Backups are verified before they are trusted / Restore of a corrupt backup
    driver::call_journal(
        &QString::from("check_backup"),
        &QString::from(failed.to_string_lossy().as_ref()),
    );
    wait_until(|| {
        driver::journal_property(&QString::from("restore_check")).to_string() == "failed"
    });
    driver::open_named(&QString::from("confirmRestore"));
    driver::settle();
    check(
        "a corrupt copy is refused with nothing changed and no red confirm",
        driver::named_text(&QString::from("restoreRefusalText"), 0)
            .to_string()
            .contains("nothing has changed")
            && driver::visible(&QString::from("chooseAnotherBackup"))
            && driver::visible(&QString::from("closeRestoreRefusal"))
            && !driver::visible(&QString::from("confirmRestore")),
        driver::named_text(&QString::from("restoreRefusalText"), 0).to_string(),
    );
    shot("warning-02-refused");

    driver::click_named(&QString::from("closeRestoreRefusal"), 0);
    driver::settle();
    // Leave the persistent marker standing: a fresh Back up now copy that passes its check is
    // what lifts the freeze.
    let _ = std::fs::remove_file(&failed);
    let _ = std::fs::remove_file(backups.join(crate::backup::FAILED_COPIES_FILE));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 400.0);
    driver::settle();
    // Scenario: note-storage / A failed backup check freezes pruning across restarts / A later good backup lifts the freeze
    driver::click_named(&QString::from("backupWarningBackUp"), 0);
    wait_until(|| {
        driver::journal_property(&QString::from("backup_warning"))
            .to_string()
            .is_empty()
    });
    driver::settle();
    let backups_json = driver::journal_property(&QString::from("backups")).to_string();
    check(
        "a passing fresh backup clears the warning and re-enables Restore",
        !driver::visible(&QString::from("backupWarning"))
            && !driver::visible(&QString::from("backupFailedCheck"))
            && driver::visible(&QString::from("restoreBackup"))
            && backups_json.contains("\"failedCheck\": false")
            && !backups_json.contains("\"failedCheck\": true"),
        format!(
            "warning={:?} warningVisible={} backups={backups_json}",
            driver::journal_property(&QString::from("backup_warning")),
            driver::visible(&QString::from("backupWarning")),
        ),
    );
    shot("warning-03-cleared");
    check_qml_diagnostics(&mut check);
    println!(
        "{}",
        if failures == 0 {
            format!("all steps passed — screenshots in {}", shots.display())
        } else {
            format!(
                "{failures} step(s) failed — screenshots in {}",
                shots.display()
            )
        }
    );
    std::process::exit(if failures == 0 { 0 } else { 1 });
}

fn rows(root: &std::path::Path) -> Vec<BlockRow> {
    let store = Store::open(root.join("lognotes.db")).expect("open the livetest database");
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    store.day(&today).expect("read today").blocks
}

fn blocks(root: &std::path::Path) -> Vec<String> {
    rows(root).into_iter().map(|block| block.content).collect()
}

fn stored_board_document(root: &std::path::Path) -> String {
    Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| store.board_by_name("Board Test").ok().flatten())
        .map(|board| board.document)
        .unwrap_or_default()
}

fn board_value() -> Value {
    serde_json::from_str(&driver::journal_property(&QString::from("board")).to_string())
        .unwrap_or(Value::Null)
}

/// The row whose editor holds `needle`, found by content: a row's index moves as rows come and go, and a
/// rendered row still reports its raw text.
fn row_with(needle: &str) -> i32 {
    (0..12)
        .find(|index| driver::editor_text(*index).to_string().contains(needle))
        .unwrap_or(0)
}

/// Waits until `settled` holds, giving up after a few seconds. Every save rebuilds the model, so a read
/// taken mid-rebuild can see a delegate that is not there yet.
pub fn run_scroll() -> ! {
    driver::capture_messages();
    let root = std::env::temp_dir().join("lognotes-livetest-scroll");
    let shots = root.join("shots");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&shots).expect("create the scroll directory");
    let database = root.join("lognotes.db");
    {
        let mut store = Store::open(&database).expect("seed the scroll store");
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let page = store.ensure_journal_page(&today).expect("today");
        for index in 0..60 {
            store
                .insert_block(
                    page,
                    None,
                    &format!("block {index} with enough text to take a full line"),
                )
                .expect("a block");
        }
        for back in [1u64, 2, 3, 4, 5, 20] {
            let date = (chrono::Local::now().date_naive() - chrono::Days::new(back))
                .format("%Y-%m-%d")
                .to_string();
            let day = store.ensure_journal_page(&date).expect("an older day");
            store
                .insert_block(day, None, &format!("older day {back}"))
                .expect("a block");
        }
    }
    crate::journal::set_database_path(database);

    let _app = QGuiApplication::new();
    let mut engine = QQmlApplicationEngine::new();
    let attached = match engine.as_mut() {
        Some(mut engine) => {
            engine.as_mut().load(&QUrl::from(MAIN_QML));
            driver::wait_ms(900);
            driver::attach(&engine)
        }
        None => false,
    };
    assert!(attached, "the QML window did not load");

    let mut failures = 0u32;
    let mut check = |label: &str, ok: bool, detail: String| {
        println!("{} {label}: {detail}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            failures += 1;
        }
    };
    let shot = |name: &str| {
        let path = shots.join(format!("{name}.png"));
        let saved = driver::save_png(&QString::from(path.to_string_lossy().as_ref()));
        println!(
            "shot {name}: {} ({})",
            if saved { "ok" } else { "FAILED" },
            path.display()
        );
    };

    wait_until(driver::journal_ready);
    driver::settle();
    shot("scroll-01-open");
    let rows = driver::row_count();
    check(
        "the seeded journal scrolls",
        rows > 20,
        format!("rows={rows}"),
    );

    let loaded_before = driver::journal_property(&QString::from("loaded_days")).to_string();
    let rev_before = driver::journal_property(&QString::from("revision")).to_string();
    driver::scroll_to_end();
    let before = driver::scroll_y(&QString::from("column"));
    wait_until(|| {
        driver::journal_property(&QString::from("loaded_days")).to_string() != loaded_before
    });
    let mut samples = Vec::new();
    for _ in 0..8 {
        driver::wait_ms(100);
        samples.push((
            driver::journal_property(&QString::from("revision")).to_string(),
            driver::journal_property(&QString::from("loaded_days")).to_string(),
            driver::scroll_y(&QString::from("column")) as i64,
        ));
    }
    let after = driver::scroll_y(&QString::from("column"));
    let rev_after = driver::journal_property(&QString::from("revision")).to_string();
    shot("scroll-02-after-load");
    check(
        "loading an older chunk keeps the scroll position",
        after > before * 0.5,
        format!("before={before} after={after} loaded={loaded_before} rows={rows}"),
    );
    let revs: std::collections::BTreeSet<_> = samples.iter().map(|(r, _, _)| r.clone()).collect();
    check(
        "the bottom does not loop revisions",
        revs.len() <= 2,
        format!("rev_before={rev_before} rev_after={rev_after} samples={samples:?}"),
    );
    check(
        "older written days are appended without a reset",
        driver::row_count() > rows,
        format!("rows_before={rows} rows_after={}", driver::row_count()),
    );
    check_qml_diagnostics(&mut check);

    std::process::exit(if failures == 0 { 0 } else { 1 });
}

fn wait_until(settled: impl Fn() -> bool) {
    wait_until_long(settled)
}

fn wait_until_long(settled: impl Fn() -> bool) {
    for _ in 0..100 {
        if settled() {
            return;
        }
        driver::wait_ms(100);
    }
}

// Press Tab until the named control holds focus. The chain includes controls that appear and
// disappear with state, so the test walks it by name rather than counting presses.
fn tab_until(target: &str, limit: usize) -> bool {
    for _ in 0..limit {
        driver::press_key(key::TAB, modifier::NONE);
        driver::wait_ms(80);
        if driver::focus_name().to_string() == target {
            return true;
        }
    }
    false
}

fn page_blocks(root: &std::path::Path, name: &str) -> Vec<String> {
    let store = Store::open(root.join("lognotes.db")).expect("open the livetest database");
    let Some(page) = store.page_by_name(name).expect("read the page") else {
        return Vec::new();
    };
    store
        .page_blocks(page.id)
        .expect("read the page's blocks")
        .into_iter()
        .map(|block| block.content)
        .collect()
}

fn depths(root: &std::path::Path) -> Vec<u32> {
    rows(root).into_iter().map(|block| block.depth).collect()
}

fn markers(root: &std::path::Path) -> Vec<Option<lognotes_core::Marker>> {
    rows(root).into_iter().map(|block| block.marker).collect()
}

fn scheduled(root: &std::path::Path) -> Vec<Option<String>> {
    rows(root)
        .into_iter()
        .map(|block| block.scheduled_date)
        .collect()
}

enum DayCloseReply {
    Chat(String),
    Http { status: u16, body: String },
    Close,
}

struct DayCloseStub {
    port: u16,
    seen: std::sync::mpsc::Receiver<String>,
    replies: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<DayCloseReply>>>,
}

impl DayCloseStub {
    fn push(&self, content: &str) {
        self.replies
            .lock()
            .expect("stub replies")
            .push_back(DayCloseReply::Chat(content.to_string()));
    }

    fn push_http(&self, status: u16, body: &str) {
        self.replies
            .lock()
            .expect("stub replies")
            .push_back(DayCloseReply::Http {
                status,
                body: body.to_string(),
            });
    }

    fn push_close(&self) {
        self.replies
            .lock()
            .expect("stub replies")
            .push_back(DayCloseReply::Close);
    }

    fn request_count(&self) -> usize {
        let mut count = 0;
        while self.seen.try_recv().is_ok() {
            count += 1;
        }
        count
    }

    fn wait_for_request(&self, timeout: std::time::Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            if self.seen.try_recv().is_ok() {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

fn block_tree(rows: &[BlockRow], id: i64) -> lognotes_core::NewBlock {
    let row = rows
        .iter()
        .find(|row| row.id == id)
        .expect("a block row in the tree");
    let children: Vec<lognotes_core::NewBlock> = rows
        .iter()
        .filter(|child| child.parent_id == Some(id))
        .map(|child| block_tree(rows, child.id))
        .collect();
    lognotes_core::NewBlock {
        text: row.content.clone(),
        marker: row.marker,
        scheduled_date: row.scheduled_date.clone(),
        children,
    }
}

fn weekly_scope_for(
    root: &std::path::Path,
    week: &lognotes_core::ai::weekly_review::WeekRange,
    today: chrono::NaiveDate,
) -> lognotes_core::ai::weekly_review::WeeklyScope {
    let store = Store::open(root.join("lognotes.db")).expect("open the weekly store");
    let settings = lognotes_core::ai::weekly_review::WeeklyReviewSettings::from_store(&store)
        .expect("weekly settings");
    match lognotes_core::ai::weekly_review::WeeklyScope::assemble(&store, week, today, &settings)
        .expect("weekly scope")
    {
        lognotes_core::ai::weekly_review::WeeklyAssembly::Ready(scope) => scope,
        lognotes_core::ai::weekly_review::WeeklyAssembly::OverBudget(stop) => {
            panic!("weekly scope refused: {}", stop.sentence)
        }
    }
}

fn run_weekly_review(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    let config_path = root.join("lognotes-ai.json");
    let saved_config = root.join("lognotes-ai.json.weekly-saved");
    let hidden_config = root.join("lognotes-ai.json.weekly-hidden");
    let _ = std::fs::remove_file(&hidden_config);
    let _ = std::fs::remove_file(&saved_config);
    let _ = std::fs::rename(&config_path, &saved_config);
    let stub = start_day_close_stub();
    write_ai_config(root, stub.port, "weekly-model", true);
    let today_date = chrono::Local::now().date_naive();
    let today = today_date.format("%Y-%m-%d").to_string();
    let current_week = lognotes_core::ai::weekly_review::current_week(today_date);
    let last_week = lognotes_core::ai::weekly_review::last_complete_week(today_date);
    let week_label = current_week.label.clone();
    let host = format!("127.0.0.1:{}", stub.port);
    let stale_announce_count = || {
        driver::named_string(
            &QString::from("mainWindow"),
            &QString::from("weeklyStaleAnnounceCount"),
        )
        .to_string()
        .parse::<u32>()
        .unwrap_or(0)
    };

    if driver::visible(&QString::from("settingsPage")) {
        driver::close_settings();
        driver::settle();
    }

    // Open Settings so the new provider file is read; Weekly review starts off.
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("valid")
    });
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 600.0);
    driver::settle();
    if ai_feature("weekly_review")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true)
    {
        driver::click_named(&QString::from("aiFeatureSwitch_weekly_review"), 0);
        wait_until(|| {
            ai_feature("weekly_review")
                .get("enabled")
                .and_then(Value::as_bool)
                == Some(false)
        });
    }
    let subview_off_hidden = !driver::visible(&QString::from("aiWeeklyReviewButton"));

    // ---- schema copy, controls and persistence -------------------------------------------
    let feature = ai_feature("weekly_review");
    let setting = |key: &str| -> Value {
        feature
            .get("settings")
            .and_then(Value::as_array)
            .and_then(|settings| {
                settings
                    .iter()
                    .find(|setting| setting.get("key").and_then(Value::as_str) == Some(key))
                    .cloned()
            })
            .unwrap_or(Value::Null)
    };
    let settings_shape_ok = feature.get("title").and_then(Value::as_str) == Some("Weekly review")
        && feature.get("blurb").and_then(Value::as_str)
            == Some(
                "Reviews a week of journal days by project: what moved, achievements, recurring blockers, open commitments and next week.",
            )
        && feature.get("leaves_the_machine").and_then(Value::as_str)
            == Some(
                "the week's journal days (or their complete day closes), open agenda rows due by the week's Sunday, and up to 300 page names.",
            )
        && feature.get("default_model_hint").and_then(Value::as_str)
            == Some("This is the feature that benefits from a stronger model.")
        && setting("schedule").get("value")
            == Some(&json!({"mode": "manual", "day": "fri", "time": "17:00"}))
        && feature.pointer("/schedule/summary").and_then(Value::as_str)
            == Some("Runs only when you start it.")
        && setting("week").get("label").and_then(Value::as_str) == Some("Week")
        && setting("week").get("value") == Some(&json!("current"))
        && setting("week").get("description").and_then(Value::as_str)
            == Some(
                "Which week a manual review reads. On a Monday with nothing written yet this week, the sheet starts on Last complete week; you can change it before sending. With Confirm before sending off the run uses this setting.",
            )
        && setting("budget_kib").get("label").and_then(Value::as_str) == Some("Input budget")
        && setting("budget_kib").get("unit").and_then(Value::as_str) == Some("KiB")
        && setting("budget_kib").get("value") == Some(&json!(64))
        && setting("budget_kib").get("min").and_then(Value::as_f64) == Some(16.0)
        && setting("budget_kib").get("max").and_then(Value::as_f64) == Some(256.0)
        && setting("budget_kib").get("step").and_then(Value::as_f64) == Some(8.0)
        && setting("max_pages").get("label").and_then(Value::as_str) == Some("Page names sent")
        && setting("max_pages").get("value") == Some(&json!(300))
        && setting("max_pages").get("min").and_then(Value::as_f64) == Some(10.0)
        && setting("max_pages").get("max").and_then(Value::as_f64) == Some(1000.0)
        && setting("max_pages").get("step").and_then(Value::as_f64) == Some(25.0)
        && setting("progress").get("label").and_then(Value::as_str) == Some("Per-project progress")
        && setting("progress").get("value") == Some(&json!(true))
        && setting("achievements").get("label").and_then(Value::as_str) == Some("Achievements")
        && setting("recurring_blockers")
            .get("label")
            .and_then(Value::as_str)
            == Some("Recurring blockers")
        && setting("open_commitments")
            .get("label")
            .and_then(Value::as_str)
            == Some("Open commitments")
        && setting("next_week").get("label").and_then(Value::as_str) == Some("Next week")
        && setting("draft_button").get("label").and_then(Value::as_str)
            == Some("Manager update draft")
        && setting("draft_button")
            .get("description")
            .and_then(Value::as_str)
            == Some("Offer Draft update in the review sheet.")
        && setting("draft_button").get("value") == Some(&json!(false))
        && setting("draft_tone").get("label").and_then(Value::as_str) == Some("Update tone")
        && setting("draft_tone")
            .get("description")
            .and_then(Value::as_str)
            == Some("Tone of the manager update draft.")
        && setting("draft_tone").get("value") == Some(&json!("plain"))
        && setting("max_items").get("label").and_then(Value::as_str) == Some("Items per section")
        && setting("max_items").get("value") == Some(&json!(7));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 600.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSettings_weekly_review"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    let expanded_controls =
        driver::visible(&QString::from("aiSetting_weekly_review_budget_kib_inc"))
            && driver::visible(&QString::from("aiSetting_weekly_review_max_pages_inc"))
            && driver::visible(&QString::from(
                "aiSetting_weekly_review_week_option_current",
            ))
            && driver::visible(&QString::from(
                "aiSetting_weekly_review_week_option_last_complete",
            ))
            && driver::visible(&QString::from("aiSetting_weekly_review_progress_control"))
            && driver::visible(&QString::from(
                "aiSetting_weekly_review_achievements_control",
            ))
            && driver::visible(&QString::from(
                "aiSetting_weekly_review_recurring_blockers_control",
            ))
            && driver::visible(&QString::from(
                "aiSetting_weekly_review_open_commitments_control",
            ))
            && driver::visible(&QString::from("aiSetting_weekly_review_next_week_control"))
            && driver::visible(&QString::from(
                "aiSetting_weekly_review_draft_button_control",
            ))
            && driver::visible(&QString::from(
                "aiSetting_weekly_review_draft_tone_option_formal",
            ))
            && driver::visible(&QString::from("aiSetting_weekly_review_max_items_inc"))
            && driver::visible(&QString::from(
                "aiSetting_weekly_review_schedule_mode_weekly",
            ))
            && driver::visible(&QString::from("aiScheduleTime_weekly_review"));
    check(
        "the Weekly review settings render every schema control with Designer copy and defaults",
        settings_shape_ok
            && expanded_controls
            && subview_off_hidden
            && ai_feature("weekly_review")
                .pointer("/badge_source")
                .and_then(Value::as_str)
                == Some("pending_run"),
        format!(
            "shape={settings_shape_ok} controls={expanded_controls} off_hidden={subview_off_hidden}"
        ),
    );

    // Change and persist the settings through the same validated setting path as the controls.
    for (key, value) in [
        ("ai.feature.weekly_review.draft_button", "true"),
        ("ai.feature.weekly_review.draft_tone", "formal"),
        ("ai.feature.weekly_review.budget_kib", "72"),
        ("ai.feature.weekly_review.max_pages", "325"),
    ] {
        driver::call_host(
            &QString::from("setAiSetting"),
            &QString::from(format!(r#"["{key}","{value}"]"#).as_str()),
        );
    }
    wait_until(|| ai_setting("weekly_review", "draft_button") == json!(true));
    wait_until(|| ai_setting("weekly_review", "draft_tone") == json!("formal"));
    wait_until(|| ai_setting("weekly_review", "budget_kib") == json!(72));
    wait_until(|| ai_setting("weekly_review", "max_pages") == json!(325));
    for (key, value) in [
        ("ai.feature.weekly_review.draft_tone", "plain"),
        ("ai.feature.weekly_review.budget_kib", "64"),
        ("ai.feature.weekly_review.max_pages", "300"),
        ("ai.feature.weekly_review.schedule.mode", "weekly"),
        ("ai.feature.weekly_review.schedule.day", "fri"),
        ("ai.feature.weekly_review.schedule.time", "17:00"),
    ] {
        driver::call_host(
            &QString::from("setAiSetting"),
            &QString::from(format!(r#"["{key}","{value}"]"#).as_str()),
        );
    }
    wait_until(|| ai_setting("weekly_review", "draft_tone") == json!("plain"));
    wait_until(|| ai_setting("weekly_review", "budget_kib") == json!(64));
    wait_until(|| ai_setting("weekly_review", "max_pages") == json!(300));
    let weekly_summary = "Runs weekly on Friday at 17:00 and sends without asking.";
    wait_until(|| {
        ai_feature("weekly_review")
            .pointer("/schedule/summary")
            .and_then(Value::as_str)
            == Some(weekly_summary)
    });
    let got_weekly_summary = ai_feature("weekly_review")
        .pointer("/schedule/summary")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.schedule.mode","manual"]"#),
    );
    wait_until(|| {
        ai_feature("weekly_review")
            .pointer("/schedule/summary")
            .and_then(Value::as_str)
            == Some("Runs only when you start it.")
    });
    // Enable Weekly review; the sub-view button appears and opens the sheet.
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 600.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSwitch_weekly_review"), 0);
    wait_until(|| {
        ai_feature("weekly_review")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiWeeklyReviewButton")));
    let subview_button = driver::visible(&QString::from("aiWeeklyReviewButton"));
    let subview_name = driver::accessible(
        &QString::from("aiWeeklyReviewButton"),
        0,
        &QString::from("name"),
    )
    .to_string();
    let subview_desc = driver::accessible(
        &QString::from("aiWeeklyReviewButton"),
        0,
        &QString::from("description"),
    )
    .to_string();
    driver::click_named(&QString::from("aiWeeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "aiConfirmCancel");
    let subview_title = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "aiWeeklyReviewButton");
    let subview_focus_back = driver::focus_name().to_string();

    // Persist across reopening the sub-view.
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 600.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSettings_weekly_review"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiSetting_weekly_review_budget_kib_inc")));
    let settings_persisted = ai_setting("weekly_review", "budget_kib") == json!(64)
        && ai_setting("weekly_review", "max_pages") == json!(300)
        && ai_setting("weekly_review", "draft_button") == json!(true)
        && ai_setting("weekly_review", "draft_tone") == json!("plain");
    shot("ai-19-weekly-settings");
    check(
        "the sub-view Weekly review button opens the sheet, returns focus and settings persist",
        subview_button
            && subview_name == "Weekly review"
            && subview_desc == "With AI. Reviews a week of your journal in a sheet."
            && subview_title == format!("Weekly review · {week_label}")
            && subview_focus_back == "aiWeeklyReviewButton"
            && settings_persisted
            && got_weekly_summary == "Runs weekly on Friday at 17:00 and sends without asking.",
        format!(
            "button={subview_button} name={subview_name:?} desc={subview_desc:?} title={subview_title:?} focus={subview_focus_back:?} persisted={settings_persisted} summary={got_weekly_summary:?}"
        ),
    );
    // Master off and a missing provider hide the sub-view Weekly review button, then restore it.
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.enabled","false"]"#),
    );
    wait_until(|| ai_state().get("enabled").and_then(Value::as_bool) == Some(false));
    driver::settle();
    let subview_master_hidden = !driver::visible(&QString::from("aiWeeklyReviewButton"));
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.enabled","true"]"#),
    );
    wait_until(|| ai_state().get("enabled").and_then(Value::as_bool) == Some(true));
    wait_until(|| driver::visible(&QString::from("aiWeeklyReviewButton")));
    let subview_master_restored = driver::visible(&QString::from("aiWeeklyReviewButton"));
    std::fs::rename(&config_path, &hidden_config).expect("hide weekly provider config");
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.confirm_before_send","true"]"#),
    );
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("missing")
    });
    driver::settle();
    let subview_provider_hidden = !driver::visible(&QString::from("aiWeeklyReviewButton"));
    std::fs::rename(&hidden_config, &config_path).expect("restore weekly provider config");
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.confirm_before_send","true"]"#),
    );
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("valid")
    });
    wait_until(|| driver::visible(&QString::from("aiWeeklyReviewButton")));
    let subview_provider_restored = driver::visible(&QString::from("aiWeeklyReviewButton"));
    check(
        "master off and a missing provider hide the sub-view Weekly review button, then restore it",
        subview_master_hidden
            && subview_master_restored
            && subview_provider_hidden
            && subview_provider_restored,
        format!(
            "master_hidden={subview_master_hidden} master_restored={subview_master_restored} provider_hidden={subview_provider_hidden} provider_restored={subview_provider_restored}"
        ),
    );
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    driver::close_settings();
    driver::settle();

    // ---- seed the current week, a project, an agenda row ---------------------------------
    let (project_source, agenda_source) = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open seed store");
        let project = store.ensure_page("Weekly Project").expect("project page");
        let ops = store.ensure_page("Weekly Ops").expect("ops page");
        let journal = store.ensure_journal_page(&today).expect("today page");
        store
            .insert_block(journal, None, "Weekly shipped card view [[Weekly Project]]")
            .expect("seed project block");
        let task = store
            .insert_block(ops, None, "Weekly open task")
            .expect("seed task");
        store
            .set_scheduled(task, Some(&today))
            .expect("schedule task");
        let last_day = store
            .ensure_journal_page(&last_week.start_string())
            .expect("last week day");
        store
            .insert_block(last_day, None, "Weekly last week seed [[Weekly Project]]")
            .expect("seed last week block");
        let _ = project;
        let scope = weekly_scope_for(root, &current_week, today_date);
        let project_source = scope
            .citable_blocks()
            .into_iter()
            .find(|block| block.content.contains("Weekly shipped card view"))
            .map(|block| block.source_id)
            .expect("project source id");
        let agenda_source = scope
            .citable_blocks()
            .into_iter()
            .find(|block| block.content == "Weekly open task")
            .map(|block| block.source_id)
            .expect("agenda source id");
        (project_source, agenda_source)
    };
    let scope_current = weekly_scope_for(root, &current_week, today_date);
    assert!(
        scope_current
            .page_names
            .iter()
            .any(|name| name == "Weekly Project"),
        "linked project page is sent as a known page name: {:?}",
        scope_current.page_names
    );
    let expected_confirm = scope_current.confirm_line(&host, "weekly-model");
    let expected_success = scope_current.success_sentence();
    let date_dest = today.clone();

    // ---- journal row availability and confirm before sending ------------------------------
    driver::click_named(&QString::from("journalButton"), 0);
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "journal");
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("weeklyReviewButton")));
    let journal_button = driver::visible(&QString::from("weeklyReviewButton"));
    let journal_name = driver::accessible(
        &QString::from("weeklyReviewButton"),
        0,
        &QString::from("name"),
    )
    .to_string();
    let journal_desc = driver::accessible(
        &QString::from("weeklyReviewButton"),
        0,
        &QString::from("description"),
    )
    .to_string();
    // Master off and a missing provider hide the journal Weekly review button, then restore it.
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.enabled","false"]"#),
    );
    wait_until(|| ai_state().get("enabled").and_then(Value::as_bool) == Some(false));
    driver::settle();
    let journal_master_hidden = !driver::visible(&QString::from("weeklyReviewButton"));
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.enabled","true"]"#),
    );
    wait_until(|| ai_state().get("enabled").and_then(Value::as_bool) == Some(true));
    wait_until(|| driver::visible(&QString::from("weeklyReviewButton")));
    let journal_master_restored = driver::visible(&QString::from("weeklyReviewButton"));
    std::fs::rename(&config_path, &hidden_config).expect("hide weekly provider config");
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.confirm_before_send","true"]"#),
    );
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("missing")
    });
    driver::settle();
    let journal_provider_hidden = !driver::visible(&QString::from("weeklyReviewButton"));
    std::fs::rename(&hidden_config, &config_path).expect("restore weekly provider config");
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.confirm_before_send","true"]"#),
    );
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("valid")
    });
    wait_until(|| driver::visible(&QString::from("weeklyReviewButton")));
    let journal_provider_restored = driver::visible(&QString::from("weeklyReviewButton"));
    check(
        "master off and a missing provider hide the journal Weekly review button, then restore it",
        journal_master_hidden
            && journal_master_restored
            && journal_provider_hidden
            && journal_provider_restored,
        format!(
            "master_hidden={journal_master_hidden} master_restored={journal_master_restored} provider_hidden={journal_provider_hidden} provider_restored={journal_provider_restored}"
        ),
    );
    let rows_before = Store::open(root.join("lognotes.db"))
        .expect("open store")
        .ai_run_log()
        .expect("run log")
        .len();
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "aiConfirmCancel");
    let confirm_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let confirm_focus = driver::focus_name().to_string();
    let sheet_json: Value =
        serde_json::from_str(&driver::journal_property(&QString::from("ai_sheet")).to_string())
            .unwrap_or(Value::Null);
    let confirm_title = sheet_json
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let confirm_week = sheet_json
        .get("week_choice")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let week_row_visible = driver::visible(&QString::from("weeklyWeekCurrent"))
        && driver::visible(&QString::from("weeklyWeekLast"));
    let confirm_clean = !driver::journal_property(&QString::from("ai_state"))
        .to_string()
        .contains("livetest-secret")
        && !confirm_line.contains("livetest-secret");
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let rows_after_cancel = Store::open(root.join("lognotes.db"))
        .expect("open store")
        .ai_run_log()
        .expect("run log")
        .len();
    let requests_after_cancel = stub.request_count();
    let journal_focus_back = driver::focus_name().to_string();
    shot("ai-20-weekly-confirm");
    check(
        "the journal Weekly review button opens the confirm with week choice, exact scope line and Cancel writes nothing",
        journal_button
            && journal_name == "Weekly review"
            && journal_desc == "With AI. Reviews a week of your journal in a sheet."
            && confirm_title == format!("Weekly review · {week_label}")
            && confirm_week == "current"
            && week_row_visible
            && confirm_line == expected_confirm
            && confirm_focus == "aiConfirmCancel"
            && confirm_clean
            && rows_before == rows_after_cancel
            && requests_after_cancel == 0
            && journal_focus_back == "weeklyReviewButton",
        format!(
            "button={journal_button} name={journal_name:?} desc={journal_desc:?} title={confirm_title:?} week={confirm_week:?} row={week_row_visible} line={confirm_line:?} expected={expected_confirm:?} focus={confirm_focus:?} clean={confirm_clean} rows={rows_before}/{rows_after_cancel} req={requests_after_cancel} back={journal_focus_back:?}"
        ),
    );

    // Week switching re-assembles the scope and updates the confirm line; the setting is unchanged.
    let scope_last = weekly_scope_for(root, &last_week, today_date);
    let expected_last_confirm = scope_last.confirm_line(&host, "weekly-model");
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("weeklyWeekLast"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiConfirmLine"), 0).to_string() == expected_last_confirm
    });
    let switched_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let setting_unchanged = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        store
            .setting("ai.feature.weekly_review.week")
            .expect("setting read")
            .is_none_or(|value| value == "current")
    };
    driver::click_named(&QString::from("weeklyWeekCurrent"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiConfirmLine"), 0).to_string() == expected_confirm
    });
    check(
        "switching This week / Last complete week updates the confirm line without writing the setting",
        switched_line == expected_last_confirm && setting_unchanged,
        format!(
            "line={switched_line:?} expected={expected_last_confirm:?} setting={setting_unchanged}"
        ),
    );

    // A root with no recorded accepted hash warns and requires Replace the review.
    let (no_hash_page, no_hash_root) = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open no-hash store");
        let page = store
            .ensure_page(lognotes_core::ai::weekly_review::PAGE_NAME)
            .expect("weekly page");
        let root_id = store
            .insert_block(
                page,
                None,
                &lognotes_core::ai::weekly_review::root_text(&week_label),
            )
            .expect("no-hash root");
        (page, root_id)
    };
    let _ = stub.request_count();
    let no_hash_reply = json!({
        "achievements": [
            {"text": "Previously reviewed line", "citations": [project_source.clone()]}
        ]
    })
    .to_string();
    stub.push(&no_hash_reply);
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let no_hash_warning = driver::named_text(&QString::from("aiWarningText"), 0).to_string();
    let expected_no_hash =
        lognotes_core::ai::weekly_review::WeeklyReplaceWarning::UnknownHash.sentence(&week_label);
    let no_hash_roots_before = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| driver::focus_name().to_string() == "aiCancel");
    let no_hash_replace_label = driver::named_text(&QString::from("aiAccept"), 0).to_string();
    let no_hash_roots_after = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    let no_hash_still_open = driver::visible(&QString::from("aiTreeList"));
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let no_hash_back = driver::named_text(&QString::from("aiAccept"), 0).to_string() == "Accept";
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        store
            .delete_block(no_hash_root)
            .expect("remove no-hash root");
        store.delete_page(no_hash_page).expect("remove test page");
    }
    let _ = stub.request_count();
    check(
        "a root with no recorded hash warns in the sheet and needs the explicit replace confirmation",
        no_hash_warning == expected_no_hash
            && no_hash_replace_label == "Replace the review"
            && no_hash_roots_before == no_hash_roots_after
            && no_hash_still_open
            && no_hash_back,
        format!(
            "warning={no_hash_warning:?} expected={expected_no_hash:?} label={no_hash_replace_label:?} same={} open={no_hash_still_open} back={no_hash_back}",
            no_hash_roots_before == no_hash_roots_after
        ),
    );

    // ---- send, result tree, partial notice, draft flow, accept subset, undo --------------
    let reply = json!({
        "projects": [
            {"name": "Weekly Project",
             "progress": [{"text": "Shipped card view", "citations": [project_source]}],
             "blocked": [{"text": "Wait on review", "citations": [project_source]}]},
            {"name": "Weekly Ops",
             "progress": [{"text": "Opened task", "citations": [agenda_source]}],
             "blocked": []}
        ],
        "achievements": [{"text": "Weekly win", "citations": [project_source]}],
        "recurring_blockers": [{"text": "Weekly recurring", "citations": [project_source]}],
        "open_commitments": [{"text": "Weekly commitment", "citations": [project_source]}],
        "next_week": [{"text": "Weekly next", "citations": [agenda_source]}]
    })
    .to_string();
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    stub.push(&reply);
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiBusyText")));
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    wait_until(|| {
        matches!(
            driver::focus_name().to_string().as_str(),
            "aiTreeList" | "aiTreeRow"
        )
    });
    let result_sentence = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    let badges: Vec<String> = (0..9)
        .map(|index| driver::named_text(&QString::from("aiTreeBadgeText"), index).to_string())
        .collect();
    let first_citation = driver::named_text(&QString::from("aiTreeCitations"), 0).to_string();
    let agenda_citation = driver::named_text(&QString::from("aiTreeCitations"), 2).to_string();
    let count_all = driver::named_text(&QString::from("aiCount"), 0).to_string();
    let draft_label = driver::named_text(&QString::from("aiExtraAction"), 0).to_string();
    let requests_after_send = stub.request_count();
    shot("ai-21-weekly-result");
    check(
        "the manual result shows project tree lines in fixed order with badges, citations and footer actions",
        result_sentence == expected_success
            && badges
                == vec![
                    "Project",
                    "Progress",
                    "Blocked",
                    "Project",
                    "Progress",
                    "Achievements",
                    "Recurring blockers",
                    "Open commitments",
                    "Next week",
                ]
            && first_citation == format!("[[{date_dest}]]")
            && agenda_citation == "[[Weekly Ops]]"
            && count_all == "9 of 9 selected"
            && draft_label == "Draft update"
            && driver::visible(&QString::from("aiAccept"))
            && driver::visible(&QString::from("aiCancel"))
            && requests_after_send == 1,
        format!(
            "sentence={result_sentence:?} expected={expected_success:?} badges={badges:?} cite1={first_citation:?} cite4={agenda_citation:?} count={count_all:?} draft={draft_label:?} req={requests_after_send}"
        ),
    );

    // Unchecking a line without dropped days shows the unchecked partial notice.
    driver::click_named(&QString::from("aiTreeCheckHit"), 8);
    driver::settle();
    let partial_unchecked = driver::named_text(&QString::from("aiNoticeText"), 0).to_string();
    let count_unchecked = driver::named_text(&QString::from("aiCount"), 0).to_string();
    driver::click_named(&QString::from("aiTreeCheckHit"), 8);
    driver::settle();
    let notice_rechecked = !driver::visible(&QString::from("aiNoticeText"));
    check(
        "unchecking a line with no dropped days shows the unchecked-line partial notice",
        partial_unchecked == lognotes_core::ai::weekly_review::PARTIAL_UNCHECKED_NOTICE
            && count_unchecked == "8 of 9 selected"
            && notice_rechecked,
        format!(
            "notice={partial_unchecked:?} count={count_unchecked:?} rechecked={notice_rechecked}"
        ),
    );

    // Draft confirm: Cancel returns to the result without a request or losing checks.
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiConfirmLine"), 0)
            .to_string()
            .starts_with("Sending 9 selected review lines")
    });
    let draft_confirm_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let expected_draft_confirm =
        lognotes_core::ai::weekly_review::draft_confirm_line(&week_label, 9, &host, "weekly-model");
    wait_until(|| driver::focus_name().to_string() == "aiConfirmCancel");
    let draft_confirm_title = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    let draft_confirm_send = driver::named_text(&QString::from("aiSend"), 0).to_string();
    let requests_before_cancel = stub.request_count();
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    wait_until(|| driver::focus_name().to_string() == "aiExtraAction");
    let draft_cancel_focus = driver::focus_name().to_string();
    let draft_cancel_kept = driver::named_text(&QString::from("aiCount"), 0).to_string()
        == "9 of 9 selected"
        && !driver::visible(&QString::from("weeklyDraftPanel"));
    let requests_after_cancel = stub.request_count();
    check(
        "Draft update confirm names checked lines, week, no journal blocks and host · model; Cancel returns to the result",
        draft_confirm_line == expected_draft_confirm
            && draft_confirm_title == format!("Weekly review · {week_label}")
            && draft_confirm_send == "Send draft"
            && requests_before_cancel == 0
            && requests_after_cancel == 0
            && draft_cancel_focus == "aiExtraAction"
            && draft_cancel_kept,
        format!(
            "line={draft_confirm_line:?} expected={expected_draft_confirm:?} title={draft_confirm_title:?} send={draft_confirm_send:?} focus={draft_cancel_focus:?} kept={draft_cancel_kept}"
        ),
    );

    // Draft call: confirm Send draft -> busy -> panel -> Copy -> stale -> Draft again -> Include.
    let draft_one = "Achievements: Shipped the weekly review\n\nAsks: Review the manager update";
    stub.push(draft_one);
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiBusyText"), 0).to_string() == "Drafting update…"
    });
    wait_until(|| driver::visible(&QString::from("weeklyDraftPanel")));
    let draft_text = driver::named_text(&QString::from("weeklyDraftText"), 0).to_string();
    let draft_title = driver::named_text(&QString::from("weeklyDraftTitle"), 0).to_string();
    let draft_copy_name =
        driver::accessible(&QString::from("weeklyDraftCopy"), 0, &QString::from("name"))
            .to_string();
    let include_role = driver::accessible(
        &QString::from("weeklyDraftInclude"),
        0,
        &QString::from("role"),
    )
    .to_string();
    let include_checked = driver::accessible(
        &QString::from("weeklyDraftInclude"),
        0,
        &QString::from("checked"),
    )
    .to_string();
    let reminder = driver::named_text(&QString::from("weeklyDraftReminder"), 0).to_string();
    let requests_after_draft = stub.request_count();
    driver::click_named(&QString::from("weeklyDraftCopy"), 0);
    wait_until(|| driver::named_text(&QString::from("weeklyDraftCopy"), 0).to_string() == "Copied");
    let copied_label = driver::named_text(&QString::from("weeklyDraftCopy"), 0).to_string();
    let clipboard = driver::clipboard_text().to_string();
    driver::wait_ms(2200);
    let copy_reset = driver::named_text(&QString::from("weeklyDraftCopy"), 0).to_string();
    let requests_after_copy = stub.request_count();
    shot("ai-22-weekly-draft");
    check(
        "Draft update shows the draft panel, Copy copies locally and turns Copied for 2 s, Include starts unchecked",
        draft_text == draft_one
            && draft_title == "Manager update · draft"
            && draft_copy_name == "Copy manager update"
            && include_role == "44"
            && include_checked == "false"
            && reminder == "Check names and figures before you paste this anywhere."
            && requests_after_draft == 1
            && copied_label == "Copied"
            && copy_reset == "Copy"
            && clipboard == draft_one
            && requests_after_copy == 0,
        format!(
            "text={draft_text:?} title={draft_title:?} copy_name={draft_copy_name:?} role={include_role} checked={include_checked} reminder={reminder:?} req={requests_after_draft} label={copied_label:?} reset={copy_reset:?} clip={clipboard:?}"
        ),
    );

    // Toggling a line makes the draft stale, clears and disables Include, and keeps Copy.
    let stale_announce_before = stale_announce_count();
    driver::click_named(&QString::from("aiTreeCheckHit"), 5);
    wait_until(|| {
        driver::named_text(&QString::from("weeklyDraftTitle"), 0).to_string()
            == "Manager update · draft (out of date)"
    });
    wait_until(|| stale_announce_count() == stale_announce_before + 1);
    let stale_announced_once = stale_announce_count() == stale_announce_before + 1;
    let stale_title = driver::named_text(&QString::from("weeklyDraftTitle"), 0).to_string();
    let stale_warning = driver::named_text(&QString::from("weeklyDraftStale"), 0).to_string();
    let include_disabled = driver::accessible(
        &QString::from("weeklyDraftInclude"),
        0,
        &QString::from("disabled"),
    )
    .to_string()
        == "true";
    let include_cleared = driver::accessible(
        &QString::from("weeklyDraftInclude"),
        0,
        &QString::from("checked"),
    )
    .to_string()
        == "false";
    let stale_copy_visible = driver::visible(&QString::from("weeklyDraftCopy"));
    let draft_again_label = driver::named_text(&QString::from("aiExtraAction"), 0).to_string();
    driver::click_named(&QString::from("aiTreeCheckHit"), 5);
    driver::settle();
    let still_stale = driver::named_text(&QString::from("weeklyDraftTitle"), 0).to_string()
        == "Manager update · draft (out of date)";
    check(
        "a checked-line change marks the draft stale, clears and disables Include, and offers Draft again",
        stale_title == "Manager update · draft (out of date)"
            && stale_warning
                == "You changed the selected lines. Draft it again before including it."
            && include_disabled
            && include_cleared
            && stale_copy_visible
            && draft_again_label == "Draft again"
            && still_stale
            && stale_announced_once,
        format!(
            "title={stale_title:?} warning={stale_warning:?} disabled={include_disabled} cleared={include_cleared} copy={stale_copy_visible} action={draft_again_label:?} still={still_stale} announced_once={stale_announced_once} count={}",
            stale_announce_count()
        ),
    );

    // Draft again confirm then Cancel keeps the stale draft without repeating the announcement.
    let _ = stub.request_count();
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    wait_until(|| {
        driver::named_text(&QString::from("weeklyDraftTitle"), 0).to_string()
            == "Manager update · draft (out of date)"
    });
    driver::settle();
    let stale_after_cancel_kept = driver::named_text(&QString::from("weeklyDraftStale"), 0)
        .to_string()
        == "You changed the selected lines. Draft it again before including it."
        && stale_announce_count() == stale_announce_before + 1;
    let stale_cancel_requests = stub.request_count();
    shot("ai-22b-weekly-stale");
    check(
        "the stale warning is announced once and Draft again confirm/Cancel does not repeat it",
        stale_after_cancel_kept && stale_cancel_requests == 0,
        format!(
            "kept={stale_after_cancel_kept} requests={stale_cancel_requests} count={} before={stale_announce_before}",
            stale_announce_count()
        ),
    );

    // Draft call error stays inside the panel; the review, checks and Accept remain usable.
    let _ = stub.request_count();
    stub.push_http(200, "not json");
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("weeklyDraftError")));
    let draft_error_text = driver::named_text(&QString::from("weeklyDraftError"), 0).to_string();
    let draft_error_raw = driver::named_text(&QString::from("weeklyDraftRaw"), 0).to_string();
    let draft_error_tree = driver::visible(&QString::from("aiTreeList"))
        && driver::named_text(&QString::from("aiCount"), 0).to_string() == "9 of 9 selected";
    let draft_error_accept = driver::visible(&QString::from("aiAccept"))
        && driver::accessible(&QString::from("aiAccept"), 0, &QString::from("disabled"))
            .to_string()
            != "true";
    let draft_error_try_again = driver::visible(&QString::from("weeklyDraftRetry"));
    driver::click_named(&QString::from("weeklyDraftRawCopy"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("weeklyDraftRawCopy"), 0).to_string() == "Copied"
    });
    let draft_error_clipboard = driver::clipboard_text().to_string();
    let requests_after_draft_error = stub.request_count();
    shot("ai-22c-weekly-draft-error");
    check(
        "a draft-call error shows in the panel with copyable raw reply while the review stays usable",
        draft_error_text.contains("something unreadable")
            && draft_error_raw == "not json"
            && draft_error_clipboard == "not json"
            && draft_error_tree
            && draft_error_accept
            && draft_error_try_again
            && requests_after_draft_error == 1,
        format!(
            "text={draft_error_text:?} raw={draft_error_raw:?} clip={draft_error_clipboard:?} tree={draft_error_tree} accept={draft_error_accept} retry={draft_error_try_again} req={requests_after_draft_error}"
        ),
    );

    // Try again regenerates from the current selection; Include then writes in the same undo.
    let draft_two = "Achievements: Final weekly draft\n\nIn progress: Manager update";
    stub.push(draft_two);
    driver::click_named(&QString::from("weeklyDraftRetry"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("weeklyDraftText"), 0).to_string() == draft_two
    });
    wait_until(|| !driver::visible(&QString::from("weeklyDraftError")));
    let redrafted_title = driver::named_text(&QString::from("weeklyDraftTitle"), 0).to_string();
    let stale_cleared_on_redraft = !driver::visible(&QString::from("weeklyDraftStale"));
    let redrafted_ok = redrafted_title == "Manager update · draft" && stale_cleared_on_redraft;
    let _ = stub.request_count();
    driver::click_named(&QString::from("weeklyDraftInclude"), 0);
    wait_until(|| {
        driver::accessible(
            &QString::from("weeklyDraftInclude"),
            0,
            &QString::from("checked"),
        )
        .to_string()
            == "true"
    });
    let include_checked_now = driver::accessible(
        &QString::from("weeklyDraftInclude"),
        0,
        &QString::from("checked"),
    )
    .to_string()
        == "true";
    let requests_before_accept = stub.request_count();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let (roots_after_accept, structure_ok, accepted_row) = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let roots =
            lognotes_core::ai::weekly_review::week_roots(&store, &week_label).expect("roots");
        let page = store
            .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
            .expect("read")
            .expect("page");
        let blocks = store.page_blocks_all(page.id).expect("blocks");
        let root = roots.first().copied().unwrap_or(-1);
        let top: Vec<String> = blocks
            .iter()
            .filter(|block| block.parent_id == Some(root))
            .map(|block| block.content.clone())
            .collect();
        let has_manager = top.contains(&"Manager update".to_string());
        let has_project = top.contains(&"[[Weekly Project]]".to_string());
        let draft_ok = blocks
            .iter()
            .any(|block| block.content == "Achievements: Final weekly draft")
            && blocks
                .iter()
                .any(|block| block.content == "In progress: Manager update");
        let row = store
            .ai_run_log()
            .expect("run log")
            .into_iter()
            .rev()
            .find(|row| {
                row.feature == "weekly_review"
                    && row.period == week_label
                    && row.accepted_at.is_some()
            });
        (roots, has_manager && has_project && draft_ok, row)
    };
    let accepted_row = accepted_row.expect("accepted weekly row");
    let accepted_ok = accepted_row.complete == Some(true)
        && accepted_row.outcome == lognotes_core::RunOutcome::Success
        && accepted_row.billed
        && accepted_row.source_hash.is_some()
        && accepted_row.output_hash.is_some()
        && accepted_row.schedule_period.as_deref() == Some(week_label.as_str())
        && accepted_row.subject_id.is_none();
    shot("ai-23-weekly-written");
    check(
        "Accept with Include writes one root plus Manager update in one step and records complete acceptance",
        roots_after_accept.len() == 1
            && structure_ok
            && include_checked_now
            && redrafted_ok
            && requests_before_accept == 0
            && accepted_ok,
        format!(
            "roots={roots_after_accept:?} structure={structure_ok} include={include_checked_now} redraft={redrafted_ok} req={requests_before_accept} row={accepted_row:?}"
        ),
    );

    // Undo removes the new root and the newly created Weekly review page (draft included).
    driver::press_key(key::Z, modifier::CTRL);
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                store
                    .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
                    .ok()
                    .flatten()
            })
            .is_none()
    });
    driver::settle();
    let undo_removed_page = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store
                .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
                .ok()
                .flatten()
        })
        .is_none();
    driver::press_key(key::Z, modifier::CTRL | modifier::SHIFT);
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                lognotes_core::ai::weekly_review::week_roots(&store, &week_label).ok()
            })
            .is_some_and(|roots| roots.len() == 1)
    });
    driver::settle();
    let redo_restored = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store
                .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
                .ok()
                .flatten()?;
            let blocks = store.page_blocks_all(page.id).ok()?;
            Some(
                blocks.iter().any(|block| block.content == "Manager update")
                    && blocks
                        .iter()
                        .any(|block| block.content == "Achievements: Final weekly draft"),
            )
        })
        .unwrap_or(false);
    check(
        "one undo removes the review, draft and newly created page; redo restores them",
        undo_removed_page && redo_restored,
        format!("undo={undo_removed_page} redo={redo_restored}"),
    );

    // Human block on the fixed page stays byte-identical across a replacement subset accept.
    let human_text = "  weekly human note\r\nbyte-identical  ";
    let human_id = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .ensure_page(lognotes_core::ai::weekly_review::PAGE_NAME)
            .expect("page");
        store
            .insert_block(page, None, human_text)
            .expect("human block")
    };
    // Run B: subset acceptance (leave Next week unchecked).
    stub.push(&reply);
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::click_named(&QString::from("aiTreeCheckHit"), 8);
    driver::settle();
    let subset_notice = driver::named_text(&QString::from("aiNoticeText"), 0).to_string();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let subset_written = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let roots =
            lognotes_core::ai::weekly_review::week_roots(&store, &week_label).expect("roots");
        let page = store
            .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
            .expect("read")
            .expect("page");
        let blocks = store.page_blocks_all(page.id).expect("blocks");
        let human_ok = blocks
            .iter()
            .find(|block| block.id == human_id)
            .is_some_and(|block| block.content == human_text);
        let root = roots.first().copied().unwrap_or(-1);
        let top: Vec<String> = blocks
            .iter()
            .filter(|block| block.parent_id == Some(root))
            .map(|block| block.content.clone())
            .collect();
        let subset_ok = !top.contains(&"Next week".to_string())
            && !top.contains(&"Manager update".to_string())
            && top.contains(&"[[Weekly Project]]".to_string());
        let row = store
            .ai_run_log()
            .expect("run log")
            .into_iter()
            .rev()
            .find(|row| {
                row.feature == "weekly_review"
                    && row.period == week_label
                    && row.accepted_at.is_some()
            })
            .expect("subset accepted row");
        (
            roots.len() == 1 && human_ok && subset_ok,
            subset_notice == lognotes_core::ai::weekly_review::PARTIAL_UNCHECKED_NOTICE,
            row.complete == Some(false) && row.source_hash.is_some(),
        )
    };
    check(
        "a subset acceptance replaces the root, keeps human blocks byte-identical and records complete=false",
        subset_written.0 && subset_written.1 && subset_written.2,
        format!("written={subset_written:?}"),
    );
    driver::press_key(key::Z, modifier::CTRL);
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                let page = store
                    .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
                    .ok()
                    .flatten()?;
                let blocks = store.page_blocks_all(page.id).ok()?;
                Some(blocks.iter().any(|block| block.content == "Manager update"))
            })
            .unwrap_or(false)
    });
    driver::settle();
    let undo_restored_draft_and_human = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store
                .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
                .ok()
                .flatten()?;
            let blocks = store.page_blocks_all(page.id).ok()?;
            Some(
                blocks
                    .iter()
                    .find(|block| block.id == human_id)
                    .is_some_and(|block| block.content == human_text)
                    && blocks.iter().any(|block| block.content == "Manager update"),
            )
        })
        .unwrap_or(false);
    driver::press_key(key::Z, modifier::CTRL | modifier::SHIFT);
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                let page = store
                    .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
                    .ok()
                    .flatten()?;
                let blocks = store.page_blocks_all(page.id).ok()?;
                Some(!blocks.iter().any(|block| block.content == "Manager update"))
            })
            .unwrap_or(false)
    });
    driver::settle();
    check(
        "undo restores the previous root including its Manager update and keeps the human block byte-identical",
        undo_restored_draft_and_human,
        format!("undo={undo_restored_draft_and_human}"),
    );

    // Hand-edit the current root: warning, two-step Replace the review.
    let edited_line = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
            .expect("read")
            .expect("page");
        let blocks = store.page_blocks_all(page.id).expect("blocks");
        let line = blocks
            .into_iter()
            .find(|block| block.content.starts_with("Shipped card view"))
            .expect("line");
        store
            .update_content(line.id, "Shipped card view (edited by hand)")
            .expect("hand edit");
        line.id
    };
    let _ = edited_line;
    stub.push(&reply);
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let warning = driver::named_text(&QString::from("aiWarningText"), 0).to_string();
    let expected_warning = format!(
        "The existing review for {week_label} was edited by hand; replacing it loses those edits."
    );
    let roots_before = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    // First Accept enters the replace confirmation and writes nothing.
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| driver::focus_name().to_string() == "aiCancel");
    let replace_label = driver::named_text(&QString::from("aiAccept"), 0).to_string();
    let replace_focus = driver::focus_name().to_string();
    let still_open = driver::visible(&QString::from("aiTreeList"));
    let roots_after_first = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let back_to_result = driver::named_text(&QString::from("aiAccept"), 0).to_string() == "Accept";
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiAccept"), 0).to_string() == "Replace the review"
    });
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let replaced = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let roots =
            lognotes_core::ai::weekly_review::week_roots(&store, &week_label).expect("roots");
        let page = store
            .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
            .expect("read")
            .expect("page");
        let blocks = store.page_blocks_all(page.id).expect("blocks");
        let human_ok = blocks
            .iter()
            .find(|block| block.id == human_id)
            .is_some_and(|block| block.content == human_text);
        let new_line = blocks
            .iter()
            .any(|block| block.content.starts_with("Shipped card view [["));
        roots.len() == 1 && human_ok && new_line
    };
    check(
        "a hand-edited root warns; first Accept writes nothing and Esc backs out; Replace the review replaces",
        warning == expected_warning
            && still_open
            && replace_label == "Replace the review"
            && replace_focus == "aiCancel"
            && roots_after_first == roots_before
            && back_to_result
            && replaced,
        format!(
            "warning={warning:?} expected={expected_warning:?} open={still_open} label={replace_label:?} focus={replace_focus:?} same={} back={back_to_result} replaced={replaced}",
            roots_after_first == roots_before
        ),
    );

    // ---- confirm before sending off: the week setting runs without a pre-send sheet ------
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.confirm_before_send","false"]"#),
    );
    wait_until(|| {
        ai_state()
            .get("confirm_before_send")
            .and_then(Value::as_bool)
            == Some(false)
    });
    let _ = stub.request_count();
    let no_confirm_roots_before = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    stub.push(&reply);
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiBusyText")));
    let no_confirm_selector = !driver::visible(&QString::from("aiConfirmLine"))
        && !driver::visible(&QString::from("weeklyWeekCurrent"));
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let no_confirm_sentence = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    let no_confirm_requests = stub.request_count();
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let no_confirm_roots_after = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.confirm_before_send","true"]"#),
    );
    wait_until(|| {
        ai_state()
            .get("confirm_before_send")
            .and_then(Value::as_bool)
            == Some(true)
    });
    check(
        "with confirm before sending off the weekly run uses the week setting without a selector and sends once",
        no_confirm_selector
            && no_confirm_sentence == expected_success
            && no_confirm_requests == 1
            && no_confirm_roots_before == no_confirm_roots_after,
        format!(
            "selector={no_confirm_selector} sentence={no_confirm_sentence:?} req={no_confirm_requests} roots_same={}",
            no_confirm_roots_before == no_confirm_roots_after
        ),
    );

    // Omitted page names appear on the sheet sentence but never in the run-log sentence.
    let extra_page_ids = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        (0..8)
            .map(|index| {
                store
                    .ensure_page(&format!("Weekly page cap {index}"))
                    .expect("extra candidate page")
            })
            .collect::<Vec<_>>()
    };
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.max_pages","10"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "max_pages") == json!(10));
    let capped_scope = weekly_scope_for(root, &current_week, today_date);
    let capped_reply = json!({
        "achievements": [
            {"text": "Capped page names line", "citations": [project_source.clone()]}
        ]
    })
    .to_string();
    let capped_run_before = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| store.ai_run_log().ok()?.iter().map(|row| row.id).max())
        .unwrap_or(0);
    let _ = stub.request_count();
    stub.push(&capped_reply);
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let capped_sheet_sentence = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    let capped_log_sentence = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().find(|row| {
                row.id > capped_run_before
                    && row.feature == "weekly_review"
                    && row.period == week_label
                    && row.outcome == lognotes_core::RunOutcome::Success
            })
        })
        .map(|row| row.sentence)
        .unwrap_or_default();
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        for id in extra_page_ids {
            store.delete_page(id).expect("remove extra candidate page");
        }
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.max_pages","300"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "max_pages") == json!(300));
    let _ = stub.request_count();
    check(
        "omitted page names stay on the sheet sentence and are never recorded in the run-log sentence",
        capped_scope.page_names_omitted > 0
            && capped_sheet_sentence == capped_scope.success_sentence()
            && capped_sheet_sentence.contains("omitted")
            && capped_log_sentence == capped_scope.run_log_sentence()
            && !capped_log_sentence.contains("omitted"),
        format!(
            "omitted={} sheet={capped_sheet_sentence:?} expected_sheet={:?} log={capped_log_sentence:?} expected_log={:?}",
            capped_scope.page_names_omitted,
            capped_scope.success_sentence(),
            capped_scope.run_log_sentence()
        ),
    );

    // ---- scheduled run: pending strip, purge modal, missed due week, chooser label -------
    let _ = stub.request_count();
    let schedule_date = today_date + chrono::Duration::days(1);
    let schedule_day_code = match schedule_date.format("%a").to_string().as_str() {
        "Mon" => "mon",
        "Tue" => "tue",
        "Wed" => "wed",
        "Thu" => "thu",
        "Fri" => "fri",
        "Sat" => "sat",
        _ => "sun",
    };
    let now_local = chrono::Local::now();
    let schedule_time = "10:00".to_string();
    let schedule = lognotes_core::ai::ScheduleConfig {
        mode: lognotes_core::ai::ScheduleMode::Weekly,
        day: match schedule_day_code {
            "mon" => lognotes_core::ai::DayOfWeek::Monday,
            "tue" => lognotes_core::ai::DayOfWeek::Tuesday,
            "wed" => lognotes_core::ai::DayOfWeek::Wednesday,
            "thu" => lognotes_core::ai::DayOfWeek::Thursday,
            "fri" => lognotes_core::ai::DayOfWeek::Friday,
            "sat" => lognotes_core::ai::DayOfWeek::Saturday,
            _ => lognotes_core::ai::DayOfWeek::Sunday,
        },
        time: schedule_time.clone(),
    };
    let scheduled_slot = schedule
        .latest_slot_date(now_local.naive_local())
        .expect("weekly due slot");
    let due_week = lognotes_core::ai::weekly_review::WeekRange::from_date(scheduled_slot);
    let due_day = due_week.start_string();
    let due_source = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store.ensure_journal_page(&due_day).expect("due day");
        store
            .insert_block(page, None, "Weekly missed week block")
            .expect("due block");
        let scope = weekly_scope_for(root, &due_week, today_date);
        scope
            .citable_blocks()
            .into_iter()
            .find(|block| block.content.contains("Weekly missed week block"))
            .map(|block| block.source_id)
            .expect("due source")
    };
    let due_reply = json!({
        "projects": [],
        "achievements": [{"text": "Reviewed the due week", "citations": [due_source]}],
        "recurring_blockers": [],
        "open_commitments": [],
        "next_week": []
    })
    .to_string();
    for (key, value) in [
        ("ai.feature.weekly_review.schedule.mode", "weekly"),
        ("ai.feature.weekly_review.schedule.day", schedule_day_code),
        (
            "ai.feature.weekly_review.schedule.time",
            schedule_time.as_str(),
        ),
    ] {
        driver::call_host(
            &QString::from("setAiSetting"),
            &QString::from(format!(r#"["{key}","{value}"]"#).as_str()),
        );
    }
    wait_until(|| {
        ai_feature("weekly_review")
            .pointer("/schedule/summary")
            .and_then(Value::as_str)
            .is_some_and(|line| line.starts_with("Runs weekly on "))
    });
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    stub.push(&due_reply);
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    let _ = stub.wait_for_request(std::time::Duration::from_secs(5));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    let pending_entry = ai_state()
        .get("pending_runs")
        .and_then(Value::as_array)
        .and_then(|runs| runs.first())
        .cloned()
        .unwrap_or(Value::Null);
    let pending_label = pending_entry
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let expected_pending_label = format!("Weekly review · {}", due_week.label);
    let pending_badge = ai_feature("weekly_review")
        .get("badge_count")
        .and_then(Value::as_u64)
        == Some(1);
    let no_auto_sheet = !driver::visible(&QString::from("aiTreeList"))
        && !driver::visible(&QString::from("aiConfirmLine"));
    wait_until(|| driver::visible(&QString::from("aiPendingStripLabel")));
    let strip_text = driver::named_text(&QString::from("aiPendingStripLabel"), 0).to_string();

    // Turning Weekly review off with the pending sheet shows the purge modal and deletes it.
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 600.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSwitch_weekly_review"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    let purge_body = driver::named_text(&QString::from("aiPurgeBody"), 0).to_string();
    driver::click_named(&QString::from("aiPurgeCancel"), 0);
    driver::settle();
    let kept_after_cancel = ai_feature("weekly_review")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true);
    driver::click_named(&QString::from("aiFeatureSwitch_weekly_review"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    driver::click_named(&QString::from("aiPurgeConfirm"), 0);
    wait_until(|| {
        ai_feature("weekly_review")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(false)
            && ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
    });
    let purged_row = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "weekly_review"
                    && row.period == due_week.label
                    && row.outcome == lognotes_core::RunOutcome::Purged
            })
        })
        .is_some();
    let purged_hidden = !driver::visible(&QString::from("aiPendingStrip"));
    // Re-enable; the purged slot reopens and prepares the due week's sheet again.
    driver::click_named(&QString::from("aiFeatureSwitch_weekly_review"), 0);
    wait_until(|| {
        ai_feature("weekly_review")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    driver::close_settings();
    driver::settle();
    stub.push(&due_reply);
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    let _ = stub.wait_for_request(std::time::Duration::from_secs(5));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    driver::settle();
    let no_auto_sheet_2 = !driver::visible(&QString::from("aiTreeList"))
        && !driver::visible(&QString::from("aiConfirmLine"));
    driver::click_named(&QString::from("aiPendingStrip"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let pending_sheet_title: String = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    let scheduled_seconds = stub.request_count();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(0));
    driver::settle();
    let (due_roots_accepted, due_tree_written) = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let roots = lognotes_core::ai::weekly_review::week_roots(&store, &due_week.label)
            .expect("due roots");
        let written = roots.first().is_some_and(|root_id| {
            store
                .page_of_block(*root_id)
                .ok()
                .and_then(|page| store.page_blocks_all(page.id).ok())
                .is_some_and(|blocks| {
                    blocks
                        .iter()
                        .any(|block| block.content.starts_with("Reviewed the due week"))
                })
        });
        let accepted = store
            .ai_run_log()
            .expect("run log")
            .into_iter()
            .rev()
            .find(|row| {
                row.feature == "weekly_review"
                    && row.period == due_week.label
                    && row.accepted_at.is_some()
            })
            .is_some_and(|row| {
                row.complete == Some(true)
                    && row.outcome == lognotes_core::RunOutcome::Success
                    && row.billed
            });
        (roots.len() == 1 && accepted, written)
    };
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.schedule.mode","manual"]"#),
    );
    wait_until(|| {
        ai_feature("weekly_review")
            .pointer("/schedule/summary")
            .and_then(Value::as_str)
            == Some("Runs only when you start it.")
    });
    shot("ai-25-weekly-scheduled");
    check(
        "a missed weekly run prepares the due week behind the strip, purges with the modal, reopens and accepts",
        pending_label == expected_pending_label
            && pending_badge
            && no_auto_sheet
            && strip_text == "AI · Weekly review is ready to review"
            && purge_body.contains("Weekly review")
            && kept_after_cancel
            && purged_row
            && purged_hidden
            && no_auto_sheet_2
            && pending_sheet_title == format!("Weekly review · {}", due_week.label)
            && scheduled_seconds == 0
            && due_roots_accepted
            && due_tree_written,
        format!(
            "label={pending_label:?} expected={expected_pending_label:?} badge={pending_badge} auto={no_auto_sheet} strip={strip_text:?} purge={purge_body:?} kept={kept_after_cancel} purged={purged_row} hidden={purged_hidden} auto2={no_auto_sheet_2} title={pending_sheet_title:?} req={scheduled_seconds} roots_accepted={due_roots_accepted} written={due_tree_written}"
        ),
    );

    // ---- multi-day budget drop: partial notice, dates, counters and one request ----------
    let _ = stub.request_count();
    let mut big_blocks = Vec::new();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open budget store");
        for offset in 0..5 {
            let day = last_week.start + chrono::Duration::days(offset);
            let date = day.format("%Y-%m-%d").to_string();
            let page = store.ensure_journal_page(&date).expect("budget day");
            let id = store
                .insert_block(
                    page,
                    None,
                    &format!("BUDGET_BIG_{offset}_{}", "b".repeat(4096)),
                )
                .expect("budget block");
            big_blocks.push(id);
        }
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.budget_kib","16"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.week","last_complete"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "budget_kib") == json!(16));
    wait_until(|| ai_setting("weekly_review", "week") == json!("last_complete"));
    let dropped_scope = weekly_scope_for(root, &last_week, today_date);
    let dropped_blocks = dropped_scope.truncated_input.blocks;
    let dropped_days = dropped_scope.truncated_input.days;
    let dropped_reply = {
        let source = dropped_scope
            .citable_blocks()
            .into_iter()
            .next()
            .map(|block| block.source_id)
            .expect("a kept source after budget drops");
        json!({
            "achievements": [{"text": "Budgeted line", "citations": [source]}]
        })
        .to_string()
    };
    stub.push(&dropped_reply);
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    let dropped_confirm = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let expected_dropped_confirm = dropped_scope.confirm_line(&host, "weekly-model");
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let dropped_sentence = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    let dropped_notice = driver::named_text(&QString::from("aiNoticeText"), 0).to_string();
    let dropped_counters = driver::named_text(&QString::from("aiCounters"), 0).to_string();
    let dropped_requests = stub.request_count();
    let expected_dropped_notice = dropped_scope
        .partial_days_sentence()
        .expect("a dropped-day partial sentence");
    let expected_dropped_counters = format!(
        "input truncated: {dropped_blocks} {} across {dropped_days} {} not sent",
        if dropped_blocks == 1 {
            "block"
        } else {
            "blocks"
        },
        if dropped_days == 1 { "day" } else { "days" }
    );
    shot("ai-24b-weekly-partial-budget");
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open budget store");
        for id in big_blocks {
            store.delete_block(id).expect("remove budget block");
        }
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.budget_kib","64"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.week","current"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "budget_kib") == json!(64));
    wait_until(|| ai_setting("weekly_review", "week") == json!("current"));
    check(
        "a multi-day budget drop reports dates, partial notice and counters with one provider request",
        dropped_days >= 2
            && dropped_blocks >= 2
            && dropped_confirm == expected_dropped_confirm
            && dropped_sentence == dropped_scope.success_sentence()
            && dropped_notice == expected_dropped_notice
            && dropped_counters == expected_dropped_counters
            && dropped_requests == 1,
        format!(
            "blocks={dropped_blocks} days={dropped_days} confirm={dropped_confirm:?} expected={expected_dropped_confirm:?} sentence={dropped_sentence:?} notice={dropped_notice:?} expected_notice={expected_dropped_notice:?} counters={dropped_counters:?} expected_counters={expected_dropped_counters:?} req={dropped_requests}"
        ),
    );

    // ---- provider failure, draft_button off and rejecting write nothing ------------------
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.draft_button","false"]"#),
    );
    wait_until(|| {
        ai_feature("weekly_review")
            .pointer("/settings")
            .and_then(Value::as_array)
            .is_some_and(|settings| {
                settings.iter().any(|setting| {
                    setting.get("key").and_then(Value::as_str) == Some("draft_button")
                        && setting.get("value").and_then(Value::as_bool) == Some(false)
                })
            })
    });
    let failure_roots_before = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    stub.push("not json");
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let failure_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let failure_raw = driver::named_text(&QString::from("aiRaw"), 0).to_string();
    driver::click_named(&QString::from("aiCopy"), 0);
    wait_until(|| driver::named_text(&QString::from("aiCopy"), 0).to_string() == "Copied");
    let failure_clipboard = driver::clipboard_text().to_string();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    let failure_roots_after = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    let failure_logged = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "weekly_review"
                    && row.period == week_label
                    && row.outcome == lognotes_core::RunOutcome::Failure
                    && row.billed
                    && row.accepted_at.is_none()
                    && row.source_hash.is_some()
            })
        })
        .is_some();
    check(
        "provider failure writes nothing and shows the FetchError sentence with copyable raw reply",
        failure_text.contains("something unreadable")
            && failure_raw == "not json"
            && failure_clipboard == "not json"
            && failure_roots_after == failure_roots_before
            && failure_logged,
        format!(
            "text={failure_text:?} raw={failure_raw:?} clip={failure_clipboard:?} same={} logged={failure_logged}",
            failure_roots_after == failure_roots_before
        ),
    );

    // draft_button off hides Draft update in the sheet; rejecting writes no draft or review.
    stub.push(&reply);
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let draft_hidden = !driver::visible(&QString::from("aiExtraAction"));
    let reject_roots_before = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let reject_roots_after = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    let rejected_row = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store
                .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
                .ok()
                .flatten()?;
            let blocks = store.page_blocks_all(page.id).ok()?;
            let no_draft = !blocks.iter().any(|block| block.content == "Manager update");
            let row = store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "weekly_review"
                    && row.period == week_label
                    && row.outcome == lognotes_core::RunOutcome::Success
                    && row.accepted_at.is_none()
            });
            Some(no_draft && row.is_some())
        })
        .unwrap_or(false);
    check(
        "draft_button off hides Draft update, and rejecting writes neither review nor draft",
        draft_hidden && reject_roots_before == reject_roots_after && rejected_row,
        format!(
            "hidden={draft_hidden} same={} row={rejected_row}",
            reject_roots_before == reject_roots_after
        ),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.draft_button","true"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "draft_button") == json!(true));

    // ---- duplicate roots refuse before confirm -------------------------------------------
    let duplicate_ids = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .ensure_page(lognotes_core::ai::weekly_review::PAGE_NAME)
            .expect("page");
        let root_text = lognotes_core::ai::weekly_review::root_text(&week_label);
        vec![
            store.insert_block(page, None, &root_text).expect("dup one"),
            store.insert_block(page, None, &root_text).expect("dup two"),
        ]
    };
    let _ = stub.request_count();
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let duplicate_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let expected_duplicate =
        lognotes_core::ai::weekly_review::duplicate_roots_sentence(&week_label);
    let duplicate_no_body = !driver::visible(&QString::from("aiTreeList"));
    let requests_after_dup = stub.request_count();
    let duplicate_refused = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "weekly_review"
                    && row.period == week_label
                    && row.outcome == lognotes_core::RunOutcome::Refused
                    && !row.billed
                    && row.accepted_at.is_none()
            })
        })
        .is_some();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        for id in duplicate_ids {
            store.delete_block(id).expect("remove duplicate root");
        }
    }
    check(
        "two roots for the week refuse before confirm with the fixed hint and a refused row",
        duplicate_text == expected_duplicate
            && duplicate_no_body
            && requests_after_dup == 0
            && duplicate_refused,
        format!(
            "text={duplicate_text:?} expected={expected_duplicate:?} no_body={duplicate_no_body} req={requests_after_dup} refused={duplicate_refused}"
        ),
    );

    // Switching weeks to a week with duplicate roots logs a refused row and keeps the selector.
    let _ = stub.request_count();
    let last_duplicate_ids = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .ensure_page(lognotes_core::ai::weekly_review::PAGE_NAME)
            .expect("page");
        let root_text = lognotes_core::ai::weekly_review::root_text(&last_week.label);
        vec![
            store
                .insert_block(page, None, &root_text)
                .expect("last dup one"),
            store
                .insert_block(page, None, &root_text)
                .expect("last dup two"),
        ]
    };
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("weeklyWeekLast"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let switch_duplicate_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let switch_duplicate_expected =
        lognotes_core::ai::weekly_review::duplicate_roots_sentence(&last_week.label);
    let switch_duplicate_selector = driver::visible(&QString::from("weeklyWeekCurrent"))
        && driver::visible(&QString::from("weeklyWeekLast"));
    let switch_duplicate_requests = stub.request_count();
    let switch_duplicate_refused = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "weekly_review"
                    && row.period == last_week.label
                    && row.outcome == lognotes_core::RunOutcome::Refused
                    && !row.billed
                    && row.accepted_at.is_none()
            })
        })
        .is_some();
    driver::click_named(&QString::from("weeklyWeekCurrent"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiConfirmLine"), 0).to_string() == expected_confirm
    });
    let switch_duplicate_back =
        driver::named_text(&QString::from("aiConfirmLine"), 0).to_string() == expected_confirm;
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        for id in last_duplicate_ids {
            store.delete_block(id).expect("remove last duplicate root");
        }
    }
    check(
        "switching weeks to duplicate roots refuses with a refused row, keeps the selector and switches back",
        switch_duplicate_text == switch_duplicate_expected
            && switch_duplicate_selector
            && switch_duplicate_requests == 0
            && switch_duplicate_refused
            && switch_duplicate_back,
        format!(
            "text={switch_duplicate_text:?} expected={switch_duplicate_expected:?} selector={switch_duplicate_selector} req={switch_duplicate_requests} refused={switch_duplicate_refused} back={switch_duplicate_back}"
        ),
    );

    // ---- single-day over budget refuses before sending -----------------------------------
    let over_day = last_week.end_string();
    let over_block = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store.ensure_journal_page(&over_day).expect("over day");
        store
            .insert_block(page, None, &"w".repeat(20 * 1024))
            .expect("huge block")
    };
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.budget_kib","16"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "budget_kib") == json!(16));
    let expected_over_stop = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let settings = lognotes_core::ai::weekly_review::WeeklyReviewSettings::from_store(&store)
            .expect("settings");
        match lognotes_core::ai::weekly_review::WeeklyScope::assemble(
            &store, &last_week, today_date, &settings,
        )
        .expect("assemble")
        {
            lognotes_core::ai::weekly_review::WeeklyAssembly::OverBudget(stop) => stop,
            lognotes_core::ai::weekly_review::WeeklyAssembly::Ready(_) => {
                panic!("expected an over-budget stop for the last complete week")
            }
        }
    };
    let _ = stub.request_count();
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("weeklyWeekLast"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let switch_budget_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let switch_budget_selector = driver::visible(&QString::from("weeklyWeekCurrent"))
        && driver::visible(&QString::from("weeklyWeekLast"));
    let switch_budget_requests = stub.request_count();
    let switch_budget_refused = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "weekly_review"
                    && row.period == last_week.label
                    && row.outcome == lognotes_core::RunOutcome::Refused
                    && !row.billed
                    && row.accepted_at.is_none()
            })
        });
    let switch_budget_row = switch_budget_refused.as_ref().is_some_and(|row| {
        row.source_hash.as_deref() == Some(expected_over_stop.source_hash.as_str())
    });
    driver::click_named(&QString::from("weeklyWeekCurrent"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiConfirmLine"), 0).to_string() == expected_confirm
    });
    let switch_budget_back =
        driver::named_text(&QString::from("aiConfirmLine"), 0).to_string() == expected_confirm;
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let _ = stub.request_count();
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("weeklyWeekLast"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    driver::press_key(key::ESCAPE, modifier::NONE);
    wait_until(|| {
        !driver::visible(&QString::from("aiErrorText"))
            && !driver::visible(&QString::from("aiConfirmLine"))
    });
    driver::settle();
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    let switch_budget_hint_reopen = driver::visible(&QString::from("aiConfirmLine"));
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let switch_budget_hint_requests = stub.request_count();
    check(
        "switching to an over-budget week logs a refused row with its source hash and keeps the selector usable",
        switch_budget_text == expected_over_stop.sentence
            && switch_budget_selector
            && switch_budget_requests == 0
            && switch_budget_row
            && switch_budget_back
            && switch_budget_hint_reopen
            && switch_budget_hint_requests == 0,
        format!(
            "text={switch_budget_text:?} expected={:?} selector={switch_budget_selector} req={switch_budget_requests} row={switch_budget_refused:?} hash={switch_budget_row} back={switch_budget_back} reopen={switch_budget_hint_reopen} hint_req={switch_budget_hint_requests}",
            expected_over_stop.sentence
        ),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.week","last_complete"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "week") == json!("last_complete"));
    let requests_before_budget = stub.request_count();
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let budget_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let budget_no_body = !driver::visible(&QString::from("aiTreeList"));
    let budget_requests = stub.request_count();
    let budget_refused = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "weekly_review"
                    && row.period == last_week.label
                    && row.outcome == lognotes_core::RunOutcome::Refused
                    && !row.billed
                    && row.accepted_at.is_none()
            })
        })
        .is_some();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        store.delete_block(over_block).expect("remove huge block");
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.budget_kib","64"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.week","current"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "budget_kib") == json!(64));
    wait_until(|| ai_setting("weekly_review", "week") == json!("current"));
    shot("ai-24-weekly-refusals");
    check(
        "a single day over budget stops before sending with the fixed sentence and a refused row",
        budget_text.contains(&format!("{over_day} alone is "))
            && budget_text.contains("KiB, plus ")
            && budget_text.contains("of agenda and page names")
            && budget_text.contains("over the 16 KiB budget; nothing was sent")
            && budget_text.contains("Raise “Input budget” under Weekly review in Settings › AI")
            && budget_no_body
            && budget_requests == 0
            && requests_before_budget == 0
            && budget_refused,
        format!(
            "text={budget_text:?} no_body={budget_no_body} req={budget_requests} refused={budget_refused}"
        ),
    );

    // ---- empty week resolves locally, zero requests; restore the week's content after ----
    let empty_anchor = last_week.anchor_string(today_date);
    let last_scope = weekly_scope_for(root, &last_week, today_date);
    let mut saved_pages: Vec<(String, Vec<lognotes_core::NewBlock>)> = Vec::new();
    let mut saved_outside_agenda: Vec<(i64, Option<Marker>)> = Vec::new();
    if !last_scope.is_empty() {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        for page in store.journal_pages().expect("journal pages") {
            let Some(day) = page.journal_date.clone() else {
                continue;
            };
            if day < last_week.start_string() || day > last_week.end_string() {
                continue;
            }
            let blocks = store.page_blocks_all(page.id).expect("blocks");
            let roots: Vec<lognotes_core::NewBlock> = blocks
                .iter()
                .filter(|block| block.parent_id.is_none())
                .map(|block| block_tree(&blocks, block.id))
                .collect();
            if !roots.is_empty() {
                saved_pages.push((day.clone(), roots));
            }
        }
        for row in store.agenda(&empty_anchor, 0).expect("agenda") {
            let in_week_day = row.journal_date.as_deref().is_some_and(|day| {
                day >= last_week.start_string().as_str() && day <= last_week.end_string().as_str()
            });
            if !in_week_day {
                saved_outside_agenda.push((row.block.id, row.block.marker));
            }
            let _ = store.set_marker(row.block.id, Some(Marker::Done));
        }
        for page in store.journal_pages().expect("journal pages") {
            let Some(day) = page.journal_date.clone() else {
                continue;
            };
            if day < last_week.start_string() || day > last_week.end_string() {
                continue;
            }
            let blocks = store.page_blocks_all(page.id).expect("blocks");
            for id in blocks
                .iter()
                .filter(|block| block.parent_id.is_none())
                .map(|block| block.id)
                .collect::<Vec<_>>()
            {
                store.delete_block(id).expect("clear week block");
            }
        }
    }
    let requests_before_empty = stub.request_count();
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    let empty_switch_started_confirm = driver::visible(&QString::from("aiConfirmLine"));
    driver::click_named(&QString::from("weeklyWeekLast"), 0);
    wait_until(|| driver::visible(&QString::from("aiResultClose")));
    let empty_sentence = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    let expected_empty = lognotes_core::ai::weekly_review::empty_local_sentence(&last_week.label);
    let empty_no_body = !driver::visible(&QString::from("aiTreeList"))
        && !driver::visible(&QString::from("aiConfirmLine"));
    let empty_close_only = driver::visible(&QString::from("aiResultClose"))
        && !driver::visible(&QString::from("aiAccept"));
    let empty_requests = stub.request_count();
    let empty_setting_unchanged = ai_setting("weekly_review", "week") == json!("current");
    let empty_row = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "weekly_review"
                    && row.period == last_week.label
                    && row.outcome == lognotes_core::RunOutcome::Empty
            })
        });
    let empty_run = empty_row.as_ref().is_some_and(|row| {
        !row.billed
            && row.source_hash.is_some()
            && row.schedule_period.as_deref() == Some(last_week.label.as_str())
            && row.accepted_at.is_none()
    });
    driver::click_named(&QString::from("aiResultClose"), 0);
    wait_until(|| !driver::visible(&QString::from("aiResultClose")));
    driver::settle();
    // Restore the content and agenda markers before the remaining livetest steps.
    if !saved_pages.is_empty() || !saved_outside_agenda.is_empty() {
        let mut store = Store::open(root.join("lognotes.db")).expect("open restore store");
        let mut ops = Vec::new();
        for (day, roots) in &saved_pages {
            ops.push(lognotes_core::ai::CompositeOp::InsertTree {
                page: lognotes_core::ai::PageRef::Journal(day.clone()),
                parent_id: None,
                after: None,
                roots: roots.clone(),
            });
        }
        if !ops.is_empty() {
            store.apply_composite(&ops).expect("restore week trees");
        }
        for (block_id, marker) in saved_outside_agenda {
            if store.page_of_block(block_id).is_ok() {
                store.set_marker(block_id, marker).expect("restore marker");
            }
        }
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.week","current"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "week") == json!("current"));
    check(
        "switching to an empty week resolves locally with the empty sentence, Close only, zero requests and an unbilled empty row",
        empty_switch_started_confirm
            && empty_sentence == expected_empty
            && empty_no_body
            && empty_close_only
            && empty_requests == 0
            && requests_before_empty == 0
            && empty_setting_unchanged
            && empty_run,
        format!(
            "started={empty_switch_started_confirm} sentence={empty_sentence:?} expected={expected_empty:?} no_body={empty_no_body} close_only={empty_close_only} req={empty_requests} setting={empty_setting_unchanged} row={empty_row:?}"
        ),
    );

    // Turn Weekly review off at the end and restore the saved provider config.
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.enabled","false"]"#),
    );
    wait_until(|| {
        ai_feature("weekly_review")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(false)
    });
    driver::settle();
    let final_hidden = !driver::visible(&QString::from("weeklyReviewButton"));
    check(
        "turning Weekly review off hides the entry buttons",
        final_hidden,
        format!("hidden={final_hidden}"),
    );
    let _ = std::fs::remove_file(&config_path);
    if saved_config.exists() {
        let _ = std::fs::rename(&saved_config, &config_path);
    }
}

fn digest_scope_for(
    root: &std::path::Path,
    page_name: &str,
    full: bool,
) -> lognotes_core::ai::project_digest::ProjectDigestScope {
    let store = Store::open(root.join("lognotes.db")).expect("open the digest store");
    let settings = lognotes_core::ai::project_digest::ProjectDigestSettings::from_store(&store)
        .expect("digest settings");
    match lognotes_core::ai::project_digest::ProjectDigestScope::assemble(
        &store, page_name, full, &settings,
    )
    .expect("assemble digest scope")
    {
        lognotes_core::ai::project_digest::ProjectDigestAssembly::Ready(scope) => scope,
        other => panic!("digest scope not ready: {other:?}"),
    }
}

fn run_project_digest(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    let config_path = root.join("lognotes-ai.json");
    let saved_config = root.join("lognotes-ai.json.digest-saved");
    let hidden_config = root.join("lognotes-ai.json.digest-hidden");
    let _ = std::fs::remove_file(&hidden_config);
    let _ = std::fs::remove_file(&saved_config);
    let _ = std::fs::rename(&config_path, &saved_config);
    let stub = start_day_close_stub();
    write_ai_config(root, stub.port, "digest-model", true);
    let today_date = chrono::Local::now().date_naive();
    let today = today_date.format("%Y-%m-%d").to_string();
    let older = (today_date - chrono::Days::new(3))
        .format("%Y-%m-%d")
        .to_string();
    let newer = (today_date - chrono::Days::new(2))
        .format("%Y-%m-%d")
        .to_string();
    let page_name = "Digest Project";

    if driver::visible(&QString::from("settingsPage")) {
        driver::close_settings();
        driver::settle();
    }
    // Seed a project page with linked days and one open agent task, plus an empty-reply project.
    let (project_id, agent_task_id) = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open digest seed store");
        let project = store.ensure_page(page_name).expect("project page");
        store
            .insert_block(project, None, "Human note stays")
            .expect("human note");
        let old_page = store.ensure_journal_page(&older).expect("old day");
        store
            .insert_block(old_page, None, "Worked on [[Digest Project]] cache")
            .expect("older source");
        let new_page = store.ensure_journal_page(&newer).expect("new day");
        store
            .insert_block(new_page, None, "[[Digest Project]] importer landed")
            .expect("newer source");
        let today_page = store.ensure_journal_page(&today).expect("today");
        let root_id = store
            .insert_block(today_page, None, "[agent] [[Digest Project]] tasks")
            .expect("agent root");
        let task = store
            .insert_block(
                today_page,
                Some(root_id),
                &format!("Review cache [[{older}]]"),
            )
            .expect("agent task");
        store.indent(task).expect("indent agent task");
        store
            .set_marker(task, Some(lognotes_core::Marker::Todo))
            .expect("todo");
        // A second project for the empty-reply / advance-only step.
        let empty_page = store.ensure_page("Empty Digest").expect("empty project");
        store
            .insert_block(empty_page, None, "Empty project note")
            .expect("note");
        let empty_day = (today_date - chrono::Days::new(1))
            .format("%Y-%m-%d")
            .to_string();
        let empty_journal = store.ensure_journal_page(&empty_day).expect("empty day");
        store
            .insert_block(empty_journal, None, "Worked on [[Empty Digest]]")
            .expect("empty source");
        (project, task)
    };
    let _ = project_id;
    let _ = agent_task_id;

    // Open Settings so the provider is read, then enable Project digest.
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("valid")
    });
    let feature_off_hidden = ai_feature("project_digest")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(false);
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.enabled","true"]"#),
    );
    wait_until(|| {
        ai_feature("project_digest")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });
    driver::settle();
    let feature = ai_feature("project_digest");
    let setting = |key: &str| -> Value {
        feature
            .get("settings")
            .and_then(Value::as_array)
            .and_then(|settings| {
                settings
                    .iter()
                    .find(|setting| setting.get("key").and_then(Value::as_str) == Some(key))
                    .cloned()
            })
            .unwrap_or(Value::Null)
    };
    let schema_ok = feature.get("title").and_then(Value::as_str) == Some("Project digest")
        && feature.get("blurb").and_then(Value::as_str)
            == Some(
                "Refreshes a project page's digest and tasks from the journal entries that link it.",
            )
        && feature.get("leaves_the_machine").and_then(Value::as_str)
            == Some(
                "the project page's notes, its current digest, its open tasks (agent tasks included), and the journal blocks that link it since the last refresh (all linked history for full re-synthesis).",
            )
        && setting("schedule").get("value")
            == Some(&json!({"mode": "manual", "day": "mon", "time": "08:00"}))
        && feature.pointer("/schedule/summary").and_then(Value::as_str)
            == Some("Runs only when you start it.")
        && setting("mode").get("value") == Some(&json!("review"))
        && setting("mode").get("label").and_then(Value::as_str) == Some("Mode")
        && setting("budget_kib").get("value") == Some(&json!(64))
        && setting("budget_kib").get("min").and_then(Value::as_f64) == Some(16.0)
        && setting("budget_kib").get("max").and_then(Value::as_f64) == Some(256.0)
        && setting("budget_kib").get("step").and_then(Value::as_f64) == Some(8.0)
        && setting("budget_kib").get("unit").and_then(Value::as_str) == Some("KiB")
        && setting("brief").get("label").and_then(Value::as_str) == Some("Brief")
        && setting("timeline").get("label").and_then(Value::as_str) == Some("Timeline")
        && setting("tasks").get("label").and_then(Value::as_str) == Some("Tasks created")
        && setting("close_tasks").get("label").and_then(Value::as_str) == Some("Tasks to close")
        && setting("max_tasks").get("label").and_then(Value::as_str) == Some("Tasks per refresh")
        && setting("max_tasks").get("value") == Some(&json!(5))
        && setting("max_tasks").get("min").and_then(Value::as_f64) == Some(1.0)
        && setting("max_tasks").get("max").and_then(Value::as_f64) == Some(20.0);
    let generic_history_hidden =
        !driver::visible(&QString::from("aiFeatureHistory_project_digest"));
    check(
        "Project digest settings render the Designer schema and hide the generic history line",
        schema_ok && generic_history_hidden && feature_off_hidden,
        format!(
            "schema={schema_ok} history_hidden={generic_history_hidden} off={feature_off_hidden}"
        ),
    );

    // ---- page header, menu, opt-in, and /digest -------------------------------------------
    driver::close_settings();
    driver::settle();
    driver::call_journal(&QString::from("open_page"), &QString::from(page_name));
    wait_until(|| {
        driver::journal_property(&QString::from("view")).to_string() == "page"
            && driver::journal_property(&QString::from("page_name")).to_string() == page_name
    });
    driver::settle();
    wait_until(|| driver::visible(&QString::from("projectDigestRefreshButton")));
    let page_button = driver::visible(&QString::from("projectDigestRefreshButton"))
        && driver::visible(&QString::from("projectDigestMenuButton"));
    let refresh_name = driver::accessible(
        &QString::from("projectDigestRefreshButton"),
        0,
        &QString::from("name"),
    )
    .to_string();
    let refresh_desc = driver::accessible(
        &QString::from("projectDigestRefreshButton"),
        0,
        &QString::from("description"),
    )
    .to_string();
    let menu_name = driver::accessible(
        &QString::from("projectDigestMenuButton"),
        0,
        &QString::from("name"),
    )
    .to_string();
    driver::click_named(&QString::from("projectDigestMenuButton"), 0);
    wait_until(|| driver::visible(&QString::from("digestMenuRefresh")));
    let menu_items = driver::named_text(&QString::from("digestMenuRefresh"), 0).to_string()
        == "Refresh digest"
        && driver::named_text(&QString::from("digestMenuFull"), 0).to_string()
            == "Full re-synthesis…"
        && driver::named_text(&QString::from("digestMenuOptIn"), 0)
            .to_string()
            .contains("Include in scheduled refresh");
    let opt_in_checked_before = driver::accessible(
        &QString::from("digestMenuOptIn"),
        0,
        &QString::from("checked"),
    )
    .to_string();
    driver::click_named(&QString::from("digestMenuOptIn"), 0);
    wait_until(|| {
        ai_feature("project_digest")
            .pointer("/opted_in_projects")
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items
                    .iter()
                    .any(|item| item.get("name").and_then(Value::as_str) == Some(page_name))
            })
    });
    driver::settle();
    let opted_after_toggle = ai_feature("project_digest")
        .pointer("/opted_in_projects")
        .and_then(Value::as_array)
        .map(|items| items.len())
        .unwrap_or(0);
    check(
        "the page header shows Refresh digest + menu and the menu opts the project in",
        page_button
            && refresh_name == "Refresh digest"
            && refresh_desc == "With AI. Updates this page's digest from linked journal entries."
            && menu_name == format!("Digest actions for {page_name}")
            && menu_items
            && opt_in_checked_before != "true"
            && opted_after_toggle == 1,
        format!(
            "button={page_button} name={refresh_name:?} desc={refresh_desc:?} menu={menu_name:?} items={menu_items} checked={opt_in_checked_before:?} opted={opted_after_toggle}"
        ),
    );

    // /digest in a block on the named page clears the token and opens the flow.
    let human_text_before = driver::rendered_text(0).to_string();
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from(" /digest"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| {
        driver::visible(&QString::from("aiConfirmLine"))
            || driver::visible(&QString::from("aiResultClose"))
    });
    driver::settle();
    let slash_confirm_open = driver::visible(&QString::from("aiConfirmLine"));
    let sheet_json: Value =
        serde_json::from_str(&driver::journal_property(&QString::from("ai_sheet")).to_string())
            .unwrap_or(Value::Null);
    let slash_sheet_title = sheet_json
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let slash_blocks_clean = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name(page_name)
            .expect("page")
            .expect("exists")
            .id;
        let contents: Vec<String> = store
            .page_blocks_all(page)
            .expect("blocks")
            .into_iter()
            .map(|block| block.content)
            .collect();
        contents
            .iter()
            .any(|text| text.trim() == "Human note stays")
            && !contents.iter().any(|text| text.contains("/digest"))
    };
    let human_text_after = driver::editor_text(0).to_string();
    let _ = (human_text_before, human_text_after);
    check(
        "/digest on a named page clears the token and opens the confirm sheet",
        slash_confirm_open
            && slash_sheet_title == format!("Project digest · {page_name}")
            && slash_blocks_clean,
        format!("open={slash_confirm_open} title={slash_sheet_title:?} clean={slash_blocks_clean}"),
    );

    // ---- incremental refresh: confirm, result, accept, undo/redo ---------------------------
    let scope = digest_scope_for(root, page_name, false);
    let host = ai_state()
        .pointer("/provider/host")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let expected_confirm = scope.confirm_line(&host, "digest-model");
    let older_block = scope
        .days
        .iter()
        .find(|day| day.date == older)
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("older source id");
    let newer_block = scope
        .days
        .iter()
        .find(|day| day.date == newer)
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("newer source id");
    let rows_before = Store::open(root.join("lognotes.db"))
        .expect("open store")
        .ai_run_log()
        .expect("log")
        .len();
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "aiConfirmCancel");
    let confirm_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let confirm_focus = driver::focus_name().to_string();
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let rows_after_cancel = Store::open(root.join("lognotes.db"))
        .expect("open store")
        .ai_run_log()
        .expect("log")
        .len();
    let cancel_requests = stub.request_count();
    let focus_back = driver::focus_name().to_string();
    check(
        "the confirm line names the project, range, context and destination and Cancel writes nothing",
        confirm_line == expected_confirm
            && confirm_line.contains(&format!("Sending {page_name}: 2 source days ({older}…{newer}); page notes, current digest and open tasks included; to {host} · digest-model."))
            && confirm_focus == "aiConfirmCancel"
            && rows_before == rows_after_cancel
            && cancel_requests == 0
            && focus_back == "projectDigestRefreshButton",
        format!(
            "line={confirm_line:?} expected={expected_confirm:?} focus={confirm_focus:?} rows={rows_before}/{rows_after_cancel} req={cancel_requests} back={focus_back:?}"
        ),
    );

    let reply = json!({
        "brief": {
            "current_state": [{"text": "Cache lives in core", "citations": [older_block]}],
            "decisions": [{"text": "SQLite is truth", "citations": [older_block]}],
            "open_questions": []
        },
        "timeline": [
            {"text": "Cache work", "citations": [older_block]},
            {"text": "Importer landed", "citations": [newer_block]}
        ],
        "tasks": [{"text": "Ship digest refresh", "citations": [older_block, newer_block]}],
        "close_tasks": [{"id": "t1"}]
    })
    .to_string();
    stub.push(&reply);
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    wait_until(|| {
        driver::focus_name().to_string() == "aiTreeList"
            || driver::focus_name().to_string() == "aiTreeRow"
    });
    driver::settle();
    let result_sheet: Value =
        serde_json::from_str(&driver::journal_property(&QString::from("ai_sheet")).to_string())
            .unwrap_or(Value::Null);
    let result_sentence = result_sheet
        .get("sentence")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let line_count = driver::accessible(&QString::from("aiTreeRow"), 0, &QString::from("name"))
        .to_string()
        .len();
    let mut badges = Vec::new();
    for index in 0..8 {
        let text = driver::named_text(&QString::from("aiTreeBadgeText"), index).to_string();
        if !text.is_empty() {
            badges.push(text);
        }
    }
    let task_note = driver::named_text(&QString::from("aiTreeNote"), 0).to_string();
    let first_citation = driver::named_text(&QString::from("aiTreeCitations"), 0).to_string();
    let row0_name =
        driver::accessible(&QString::from("aiTreeRow"), 0, &QString::from("name")).to_string();
    let count_label = driver::named_text(&QString::from("aiCount"), 0).to_string();
    let _ = line_count;
    shot("ai-30-digest-result");
    check(
        "the digest result shows the ordered body, task source day, citations and accessible name",
        result_sentence
            == format!("Drafted a refresh of {page_name} from 2 source days ({older}…{newer}).")
            && badges
                == vec![
                    "Current state",
                    "Decisions",
                    "Timeline",
                    "Timeline",
                    "Tasks created",
                    "Tasks to close",
                ]
            && task_note == format!("Source day {newer}")
            && first_citation == format!("[[{older}]]")
            && row0_name.contains("Cache lives in core")
            && row0_name.contains("Current state")
            && row0_name.contains(&format!("[[{older}]]"))
            && count_label == "6 of 6 selected",
        format!(
            "sentence={result_sentence:?} badges={badges:?} note={task_note:?} first={first_citation:?} row0={row0_name:?} count={count_label:?}"
        ),
    );
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let after_accept = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name(page_name)
            .expect("page")
            .expect("exists")
            .id;
        let blocks = store.page_blocks_all(page).expect("blocks");
        let today_page = store
            .journal_page(&today)
            .expect("today")
            .expect("exists")
            .id;
        let today_blocks = store.page_blocks_all(today_page).expect("today blocks");
        (
            blocks
                .iter()
                .any(|b| b.content.trim() == "Human note stays"),
            blocks
                .iter()
                .any(|b| b.content == "## Agent digest (auto-generated)"),
            blocks
                .iter()
                .any(|b| b.content.contains("Cache lives in core")),
            blocks
                .iter()
                .filter(|b| b.content.starts_with(&format!("{older}: ")))
                .count(),
            today_blocks
                .iter()
                .any(|b| b.content.contains("Ship digest refresh")),
            today_blocks.iter().any(|b| {
                b.content.contains("Review cache") && b.marker == Some(lognotes_core::Marker::Done)
            }),
        )
    };
    check(
        "Accept writes the digest, keeps human notes, creates the [agent] task and closes the named one",
        after_accept == (true, true, true, 1, true, true),
        format!("after={after_accept:?}"),
    );
    // One undo, then redo to keep the digest for the later steps.
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    let after_undo = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name(page_name)
            .expect("page")
            .expect("exists")
            .id;
        let blocks = store.page_blocks_all(page).expect("blocks");
        let today_page = store
            .journal_page(&today)
            .expect("today")
            .expect("exists")
            .id;
        let today_blocks = store.page_blocks_all(today_page).expect("today blocks");
        (
            blocks
                .iter()
                .any(|b| b.content.trim() == "Human note stays"),
            !blocks
                .iter()
                .any(|b| b.content == "## Agent digest (auto-generated)"),
            !today_blocks
                .iter()
                .any(|b| b.content.contains("Ship digest refresh")),
            today_blocks.iter().any(|b| {
                b.content.contains("Review cache") && b.marker == Some(lognotes_core::Marker::Todo)
            }),
        )
    };
    check(
        "one Ctrl+Z restores the page and the journal together",
        after_undo == (true, true, true, true),
        format!("undo={after_undo:?}"),
    );
    driver::press_key(key::Z, modifier::CTRL | modifier::SHIFT);
    driver::settle();
    let _ = stub.request_count();

    // Nothing new: local empty row, zero calls, Close only.
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiResultClose")));
    driver::settle();
    let nothing_sheet: Value =
        serde_json::from_str(&driver::journal_property(&QString::from("ai_sheet")).to_string())
            .unwrap_or(Value::Null);
    let nothing_sentence = nothing_sheet
        .get("sentence")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let nothing_calls = stub.request_count();
    driver::click_named(&QString::from("aiResultClose"), 0);
    wait_until(|| !driver::visible(&QString::from("aiResultClose")));
    driver::settle();
    check(
        "nothing new reports the sentence with zero provider calls and no body",
        nothing_sentence == format!("Nothing new since {newer}; no provider call was made.")
            && nothing_calls == 0,
        format!("sentence={nothing_sentence:?} calls={nothing_calls}"),
    );

    // ---- hand-edited warning and two-step replace -----------------------------------------
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name(page_name)
            .expect("page")
            .expect("exists")
            .id;
        let blocks = store.page_blocks_all(page).expect("blocks");
        let line = blocks
            .iter()
            .find(|block| block.content.contains("Cache lives in core"))
            .expect("brief line");
        store
            .update_content(line.id, "Cache lives in core (hand edit)")
            .expect("hand edit");
        let today_page = store
            .journal_page(&today)
            .expect("today")
            .expect("exists")
            .id;
        store
            .insert_block(today_page, None, "New [[Digest Project]] source")
            .expect("new source");
    }
    let scope2 = digest_scope_for(root, page_name, false);
    let today_block = scope2
        .days
        .iter()
        .find(|day| day.date == today)
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("today source id");
    let reply2 = json!({
        "brief": {"current_state": [{"text": "Cache lives in core updated", "citations": [today_block]}]},
        "timeline": [{"text": "Digest refreshed", "citations": [today_block]}]
    })
    .to_string();
    stub.push(&reply2);
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let warning_text = driver::named_text(&QString::from("aiWarningText"), 0).to_string();
    let accept_before = driver::named_text(&QString::from("aiAccept"), 0).to_string();
    driver::click_named(&QString::from("aiAccept"), 0);
    driver::settle();
    let still_open_confirm = driver::visible(&QString::from("aiTreeList"));
    let accept_replace = driver::named_text(&QString::from("aiAccept"), 0).to_string();
    let hand_edit_still = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name(page_name)
            .expect("page")
            .expect("exists")
            .id;
        store
            .page_blocks_all(page)
            .expect("blocks")
            .iter()
            .any(|block| block.content == "Cache lives in core (hand edit)")
    };
    // Esc backs out of replace to the result with checks intact.
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    let back_to_result = driver::visible(&QString::from("aiTreeList"))
        && driver::named_text(&QString::from("aiAccept"), 0).to_string() == "Accept";
    driver::click_named(&QString::from("aiAccept"), 0);
    driver::settle();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let replaced = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name(page_name)
            .expect("page")
            .expect("exists")
            .id;
        let blocks = store.page_blocks_all(page).expect("blocks");
        blocks
            .iter()
            .any(|block| block.content.contains("Cache lives in core updated"))
            && !blocks
                .iter()
                .any(|block| block.content == "Cache lives in core (hand edit)")
    };
    check(
        "a hand-edited digest warns and requires Replace the digest; Esc returns and the second press writes",
        warning_text.contains("was edited by hand")
            && accept_before == "Accept"
            && still_open_confirm
            && accept_replace == "Replace the digest"
            && hand_edit_still
            && back_to_result
            && replaced,
        format!(
            "warning={warning_text:?} before={accept_before:?} open={still_open_confirm} replace={accept_replace:?} still={hand_edit_still} back={back_to_result} replaced={replaced}"
        ),
    );

    // Full re-synthesis from the page menu always confirms with its larger scope and Cancel sends nothing.
    let _ = stub.request_count();
    driver::click_named(&QString::from("projectDigestMenuButton"), 0);
    wait_until(|| driver::visible(&QString::from("digestMenuFull")));
    driver::click_named(&QString::from("digestMenuFull"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "aiConfirmCancel");
    let full_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let full_warning = driver::named_text(&QString::from("digestFullWarning"), 0).to_string();
    let full_send = driver::named_text(&QString::from("aiSend"), 0).to_string();
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let full_calls = stub.request_count();
    let full_focus_back = driver::focus_name().to_string();
    check(
        "Full re-synthesis warns with the larger scope, labels its Send button and Cancel sends nothing",
        full_line.starts_with(&format!("Sending {page_name} in full: 3 source days ("))
            && full_warning.contains("Full re-synthesis reads all 3 linked source days again")
            && full_warning.ends_with(").")
            && full_send == "Send full re-synthesis"
            && full_calls == 0
            && full_focus_back == "projectDigestRefreshButton",
        format!(
            "line={full_line:?} warning={full_warning:?} send={full_send:?} calls={full_calls} back={full_focus_back:?}"
        ),
    );

    // ---- empty reply and advance-only ----------------------------------------------------
    let empty_scope = digest_scope_for(root, "Empty Digest", false);
    let empty_block = empty_scope
        .days
        .iter()
        .flat_map(|day| day.blocks.iter())
        .map(|block| block.source_id.clone())
        .next()
        .expect("empty project source id");
    let _ = empty_block;
    stub.push("{}");
    driver::call_journal(&QString::from("open_page"), &QString::from("Empty Digest"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Empty Digest"
    });
    driver::settle();
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiResultExtraAction")));
    driver::settle();
    let empty_sheet: Value =
        serde_json::from_str(&driver::journal_property(&QString::from("ai_sheet")).to_string())
            .unwrap_or(Value::Null);
    let empty_sentence = empty_sheet
        .get("sentence")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let advance_label = driver::named_text(&QString::from("aiResultExtraAction"), 0).to_string();
    let empty_close_focus = driver::focus_name().to_string();
    driver::click_named(&QString::from("aiResultExtraAction"), 0);
    wait_until(|| !driver::visible(&QString::from("aiResultExtraAction")));
    driver::settle();
    let advanced = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name("Empty Digest")
            .expect("page")
            .expect("exists")
            .id;
        store
            .page_blocks_all(page)
            .expect("blocks")
            .iter()
            .any(|block| block.content.starts_with("Last consolidated:"))
    };
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    let advance_undone = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name("Empty Digest")
            .expect("page")
            .expect("exists")
            .id;
        !store
            .page_blocks_all(page)
            .expect("blocks")
            .iter()
            .any(|block| block.content == "## Agent digest (auto-generated)")
    };
    driver::press_key(key::Z, modifier::CTRL | modifier::SHIFT);
    driver::settle();
    check(
        "an empty model reply prepares the advance-only sheet and Mark consolidated writes only the marker with one undo",
        empty_sentence == "The model found nothing to consolidate from 1 source day."
            && advance_label
                == format!(
                    "Mark consolidated through {} anyway",
                    (today_date - chrono::Days::new(1)).format("%Y-%m-%d")
                )
            && empty_close_focus == "aiResultClose"
            && advanced
            && advance_undone,
        format!(
            "sentence={empty_sentence:?} label={advance_label:?} focus={empty_close_focus:?} advanced={advanced} undone={advance_undone}"
        ),
    );

    // ---- Refresh all: all opt-in projects with nothing new needs zero calls ----------------
    // Empty Digest is up to date; opt Digest Project in too (it is up to date through today).
    driver::call_journal(&QString::from("open_page"), &QString::from(page_name));
    wait_until(|| driver::journal_property(&QString::from("page_name")).to_string() == page_name);
    driver::settle();
    driver::click_named(&QString::from("projectDigestMenuButton"), 0);
    wait_until(|| driver::visible(&QString::from("digestMenuOptIn")));
    let already_opted = ai_feature("project_digest")
        .pointer("/opted_in_projects")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            items
                .iter()
                .any(|item| item.get("name").and_then(Value::as_str) == Some(page_name))
        });
    if !already_opted {
        driver::click_named(&QString::from("digestMenuOptIn"), 0);
        wait_until(|| {
            ai_feature("project_digest")
                .pointer("/opted_in_projects")
                .and_then(Value::as_array)
                .is_some_and(|items| items.len() >= 1)
        });
    } else {
        driver::press_key(key::ESCAPE, modifier::NONE);
        driver::settle();
    }
    // Empty Digest is not opted in yet; opt it in from its menu.
    driver::call_journal(&QString::from("open_page"), &QString::from("Empty Digest"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Empty Digest"
    });
    driver::settle();
    if !ai_feature("project_digest")
        .pointer("/opted_in_projects")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            items
                .iter()
                .any(|item| item.get("name").and_then(Value::as_str) == Some("Empty Digest"))
        })
    {
        driver::click_named(&QString::from("projectDigestMenuButton"), 0);
        wait_until(|| driver::visible(&QString::from("digestMenuOptIn")));
        driver::click_named(&QString::from("digestMenuOptIn"), 0);
        wait_until(|| {
            ai_feature("project_digest")
                .pointer("/opted_in_projects")
                .and_then(Value::as_array)
                .is_some_and(|items| items.len() >= 2)
        });
    }
    let _ = stub.request_count();
    if driver::visible(&QString::from("settingsPage")) {
        driver::close_settings();
        driver::settle();
    }
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    driver::settle();
    let refresh_all_visible = driver::visible(&QString::from("aiProjectDigestRefreshAll"));
    driver::call_host(
        &QString::from("startRefreshAllDigest"),
        &QString::from("[]"),
    );
    wait_until(|| driver::visible(&QString::from("aiResultClose")));
    driver::settle();
    let batch_sheet: Value =
        serde_json::from_str(&driver::journal_property(&QString::from("ai_sheet")).to_string())
            .unwrap_or(Value::Null);
    let batch_title = batch_sheet
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let batch_sentence = batch_sheet
        .get("sentence")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let batch_calls = stub.request_count();
    let calls_before_batch = 0usize;
    driver::click_named(&QString::from("aiResultClose"), 0);
    wait_until(|| !driver::visible(&QString::from("aiResultClose")));
    driver::settle();
    check(
        "Refresh all with nothing new skips confirm, makes zero calls and summarizes the batch",
        refresh_all_visible
            && batch_title == "Refresh all opted-in projects"
            && batch_sentence.contains("nothing new")
            && batch_calls == calls_before_batch,
        format!(
            "title={batch_title:?} sentence={batch_sentence:?} calls={batch_calls}/{calls_before_batch}"
        ),
    );

    if driver::visible(&QString::from("aiBackButton")) {
        driver::click_named(&QString::from("aiBackButton"), 0);
        driver::settle();
    }
    driver::close_settings();
    driver::settle();
    // ---- Auto mode: manual refresh applies without a sheet and announces on the note line ----
    let auto_day = (today_date - chrono::Days::new(4))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open auto seed store");
        let page = store.ensure_page("Auto Digest").expect("auto page");
        store
            .insert_block(page, None, "Auto human note")
            .expect("auto note");
        let day = store.ensure_journal_page(&auto_day).expect("auto day");
        store
            .insert_block(day, None, "Worked on [[Auto Digest]] today")
            .expect("auto source");
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.mode","auto"]"#),
    );
    wait_until(|| ai_setting("project_digest", "mode") == json!("auto"));
    driver::call_journal(&QString::from("open_page"), &QString::from("Auto Digest"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Auto Digest"
    });
    driver::settle();
    let auto_scope = digest_scope_for(root, "Auto Digest", false);
    let auto_source = auto_scope
        .days
        .iter()
        .flat_map(|day| day.blocks.iter())
        .map(|block| block.source_id.clone())
        .next()
        .expect("auto source id");
    let auto_reply = json!({
        "brief": {"current_state": [{"text": "Auto brief line", "citations": [auto_source]}]},
        "timeline": [{"text": "Auto timeline", "citations": [auto_source]}],
        "tasks": [{"text": "Auto task", "citations": [auto_source]}]
    })
    .to_string();
    let _ = stub.request_count();
    stub.push(&auto_reply);
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| note().contains("Ctrl+Z undoes it."));
    driver::settle();
    let auto_note = note();
    let auto_no_sheet = !driver::visible(&QString::from("aiConfirmLine"))
        && !driver::visible(&QString::from("aiTreeList"));
    let auto_written = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name("Auto Digest")
            .expect("page")
            .expect("exists")
            .id;
        store
            .page_blocks_all(page)
            .expect("blocks")
            .iter()
            .any(|block| block.content == "## Agent digest (auto-generated)")
    };
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    let auto_undone = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name("Auto Digest")
            .expect("page")
            .expect("exists")
            .id;
        !store
            .page_blocks_all(page)
            .expect("blocks")
            .iter()
            .any(|block| block.content == "## Agent digest (auto-generated)")
    };
    check(
        "Auto mode applies without a sheet, reports on the note line with Ctrl+Z and never clears the brief",
        auto_note
            == format!(
                "Refreshed Auto Digest through {auto_day}: 1 task created. Ctrl+Z undoes it."
            )
            && auto_no_sheet
            && auto_written
            && auto_undone,
        format!(
            "note={auto_note:?} no_sheet={auto_no_sheet} written={auto_written} undone={auto_undone}"
        ),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.mode","review"]"#),
    );
    wait_until(|| ai_setting("project_digest", "mode") == json!("review"));

    // ---- Over-budget fixed context: hint sentence, zero calls, names the budget setting ----
    let budget_day = (today_date - chrono::Days::new(5))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open budget store");
        let page = store.ensure_page("Tiny Budget").expect("budget page");
        store
            .insert_block(page, None, &"x".repeat(20_000))
            .expect("huge note");
        let day = store.ensure_journal_page(&budget_day).expect("budget day");
        store
            .insert_block(day, None, "Worked on [[Tiny Budget]]")
            .expect("budget source");
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.budget_kib","16"]"#),
    );
    wait_until(|| ai_setting("project_digest", "budget_kib") == json!(16));
    driver::call_journal(&QString::from("open_page"), &QString::from("Tiny Budget"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Tiny Budget"
    });
    driver::settle();
    let _ = stub.request_count();
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiClose")));
    driver::settle();
    let budget_hint = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let budget_calls = stub.request_count();
    driver::click_named(&QString::from("aiClose"), 0);
    wait_until(|| !driver::visible(&QString::from("aiClose")));
    driver::settle();
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.budget_kib","64"]"#),
    );
    wait_until(|| ai_setting("project_digest", "budget_kib") == json!(64));
    check(
        "fixed context over budget shows the explained refusal naming the budget setting with zero calls",
        budget_hint.starts_with("[[Tiny Budget]] context alone is")
            && budget_hint.contains("over the 16 KiB budget; nothing was sent.")
            && budget_hint.contains("Raise Input budget under Project digest in Settings › AI")
            && budget_calls == 0,
        format!("hint={budget_hint:?} calls={budget_calls}"),
    );

    // ---- Clear the existing brief through the warning/Replace gate ------------------------
    let clear_brief_day = (today_date - chrono::Days::new(7))
        .format("%Y-%m-%d")
        .to_string();
    let clear_brief_new = (today_date - chrono::Days::new(6))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open clear brief store");
        let page = store
            .ensure_page("Clear Brief Project")
            .expect("clear brief page");
        store
            .insert_block(page, None, "Clear brief human note")
            .expect("clear brief note");
        let old_journal = store
            .ensure_journal_page(&clear_brief_day)
            .expect("clear brief old day");
        store
            .insert_block(old_journal, None, "Worked on [[Clear Brief Project]] old")
            .expect("clear brief old source");
        let new_journal = store
            .ensure_journal_page(&clear_brief_new)
            .expect("clear brief new day");
        store
            .insert_block(new_journal, None, "Worked on [[Clear Brief Project]] new")
            .expect("clear brief new source");
        store
            .apply_consolidation(&lognotes_core::ConsolidationRequest {
                page: "Clear Brief Project".to_string(),
                through: clear_brief_day.clone(),
                brief: lognotes_core::Brief {
                    current_state: vec![lognotes_core::BriefItem {
                        text: "Old brief line".to_string(),
                        sources: vec![clear_brief_day.clone()],
                    }],
                    ..Default::default()
                },
                timeline_entries: Vec::new(),
                tasks_to_create: Vec::new(),
                task_updates: Vec::new(),
                clear_brief: false,
                expected_base: None,
            })
            .expect("seed clear brief digest");
    }
    driver::call_journal(
        &QString::from("open_page"),
        &QString::from("Clear Brief Project"),
    );
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Clear Brief Project"
    });
    driver::settle();
    let clear_scope = digest_scope_for(root, "Clear Brief Project", false);
    let clear_source = clear_scope
        .days
        .iter()
        .flat_map(|day| day.blocks.iter())
        .map(|block| block.source_id.clone())
        .next()
        .expect("clear brief source id");
    stub.push(
        &json!({"tasks": [{"text": "Clear brief task", "citations": [clear_source]}]}).to_string(),
    );
    let _ = stub.request_count();
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let clear_available = driver::visible(&QString::from("digestClearBrief"));
    let clear_warning_before = driver::named_text(&QString::from("aiWarningText"), 0).to_string();
    driver::click_named(&QString::from("digestClearBrief"), 0);
    driver::settle();
    let clear_warning_after = driver::named_text(&QString::from("aiWarningText"), 0).to_string();
    let clear_accept_label = driver::named_text(&QString::from("aiAccept"), 0).to_string();
    driver::click_named(&QString::from("aiAccept"), 0);
    driver::settle();
    let clear_replace_label = driver::named_text(&QString::from("aiAccept"), 0).to_string();
    let clear_confirm_open = driver::visible(&QString::from("aiTreeList"));
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let clear_applied = {
        let store = Store::open(root.join("lognotes.db")).expect("open clear brief store");
        let page = store
            .page_by_name("Clear Brief Project")
            .expect("page")
            .expect("exists")
            .id;
        let blocks = store.page_blocks_all(page).expect("clear brief blocks");
        !blocks
            .iter()
            .any(|block| block.content.contains("Old brief line"))
            && blocks
                .iter()
                .any(|block| block.content.starts_with("Last consolidated:"))
    };
    check(
        "ticking Clear the existing brief triggers the warning and Replace the digest confirmation and clears the brief",
        clear_available
            && clear_warning_before.is_empty()
            && clear_warning_after.contains("predates the run history")
            && clear_accept_label == "Accept"
            && clear_replace_label == "Replace the digest"
            && clear_confirm_open
            && clear_applied,
        format!(
            "available={clear_available} before={clear_warning_before:?} after={clear_warning_after:?} accept={clear_accept_label:?} replace={clear_replace_label:?} open={clear_confirm_open} applied={clear_applied}"
        ),
    );

    // ---- Duplicate digest sections: explained hint, refused row and no provider call -------
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open duplicate store");
        let page = store
            .ensure_page("Duplicate Digest")
            .expect("duplicate page");
        store
            .insert_block(page, None, "## Agent digest (auto-generated)")
            .expect("first digest heading");
        store
            .insert_block(page, None, "## Agent digest (auto-generated)")
            .expect("second digest heading");
    }
    driver::call_journal(
        &QString::from("open_page"),
        &QString::from("Duplicate Digest"),
    );
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Duplicate Digest"
    });
    driver::settle();
    let _ = stub.request_count();
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiClose")));
    driver::settle();
    let duplicate_hint = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let duplicate_calls = stub.request_count();
    driver::click_named(&QString::from("aiClose"), 0);
    wait_until(|| !driver::visible(&QString::from("aiClose")));
    driver::settle();
    let duplicate_refused = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store.page_by_name("Duplicate Digest").ok().flatten()?;
            store
                .ai_run_log()
                .ok()?
                .into_iter()
                .filter(|row| row.feature == "project_digest" && row.subject_id == Some(page.id))
                .max_by_key(|row| row.id)
        })
        .is_some_and(|row| {
            row.outcome == lognotes_core::RunOutcome::Refused
                && !row.billed
                && row.sentence == "refused, duplicate digest sections"
        });
    check(
        "duplicate digest sections show the explained hint, log refused and make zero calls",
        duplicate_hint
            == "There is more than one “Agent digest (auto-generated)” section on Duplicate Digest. Delete the extra ones, then refresh again; nothing was written."
            && duplicate_calls == 0
            && duplicate_refused,
        format!("hint={duplicate_hint:?} calls={duplicate_calls} refused={duplicate_refused}"),
    );

    // ---- Full re-synthesis over budget refuses before sending -----------------------------
    let full_budget_day1 = (today_date - chrono::Days::new(9))
        .format("%Y-%m-%d")
        .to_string();
    let full_budget_day2 = (today_date - chrono::Days::new(8))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open full budget store");
        store.ensure_page("Full Budget").expect("full budget page");
        for date in [&full_budget_day1, &full_budget_day2] {
            let page = store.ensure_journal_page(date).expect("full budget day");
            store
                .insert_block(
                    page,
                    None,
                    &format!("[[Full Budget]] {}", "f".repeat(40_000)),
                )
                .expect("full budget source");
        }
    }
    driver::call_journal(&QString::from("open_page"), &QString::from("Full Budget"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Full Budget"
    });
    driver::settle();
    let _ = stub.request_count();
    driver::click_named(&QString::from("projectDigestMenuButton"), 0);
    wait_until(|| driver::visible(&QString::from("digestMenuFull")));
    driver::click_named(&QString::from("digestMenuFull"), 0);
    wait_until(|| driver::visible(&QString::from("aiClose")));
    driver::settle();
    let full_budget_hint = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let full_budget_calls = stub.request_count();
    driver::click_named(&QString::from("aiClose"), 0);
    wait_until(|| !driver::visible(&QString::from("aiClose")));
    driver::settle();
    check(
        "full re-synthesis over budget explains the full history and makes zero calls",
        full_budget_hint.starts_with("The full history is")
            && full_budget_hint.contains("over the 64 KiB budget; nothing was sent.")
            && full_budget_hint
                .contains("Raise Input budget under Project digest in Settings › AI")
            && full_budget_calls == 0,
        format!("hint={full_budget_hint:?} calls={full_budget_calls}"),
    );

    // ---- Deferral: later days wait for the next refresh -----------------------------------
    let deferred_day1 = (today_date - chrono::Days::new(11))
        .format("%Y-%m-%d")
        .to_string();
    let deferred_day2 = (today_date - chrono::Days::new(10))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open deferred store");
        store
            .ensure_page("Deferred Project")
            .expect("deferred page");
        for date in [&deferred_day1, &deferred_day2] {
            let page = store.ensure_journal_page(date).expect("deferred day");
            store
                .insert_block(
                    page,
                    None,
                    &format!("[[Deferred Project]] {}", "d".repeat(9000)),
                )
                .expect("deferred source");
        }
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.budget_kib","16"]"#),
    );
    wait_until(|| ai_setting("project_digest", "budget_kib") == json!(16));
    driver::call_journal(
        &QString::from("open_page"),
        &QString::from("Deferred Project"),
    );
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Deferred Project"
    });
    driver::settle();
    let deferred_scope = digest_scope_for(root, "Deferred Project", false);
    let deferred_source1 = deferred_scope
        .days
        .iter()
        .flat_map(|day| day.blocks.iter())
        .map(|block| block.source_id.clone())
        .next()
        .expect("deferred source one");
    let deferred_notice_expected = deferred_scope.deferred_sentence().expect("deferred notice");
    stub.push(
        &json!({
            "brief": {"current_state": [{"text": "Deferred brief", "citations": [deferred_source1]}]},
            "timeline": [{"text": "Deferred timeline", "citations": [deferred_source1]}]
        })
        .to_string(),
    );
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let deferred_confirm_notice =
        driver::named_text(&QString::from("digestConfirmDeferred"), 0).to_string();
    let deferred_confirm_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let deferred_result_notice = driver::named_text(&QString::from("aiNoticeText"), 0).to_string();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let deferred_scope2 = digest_scope_for(root, "Deferred Project", false);
    let deferred_second_only = deferred_scope2.days.len() == 1
        && deferred_scope2.days[0].date == deferred_day2
        && deferred_scope2.deferred_dates.is_empty();
    let deferred_source2 = deferred_scope2
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("deferred source two");
    stub.push(
        &json!({
            "timeline": [{"text": "Second deferred timeline", "citations": [deferred_source2]}]
        })
        .to_string(),
    );
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let deferred_confirm_line2 = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let deferred_second_written = {
        let store = Store::open(root.join("lognotes.db")).expect("open deferred store");
        let page = store
            .page_by_name("Deferred Project")
            .expect("page")
            .expect("exists")
            .id;
        let blocks = store.page_blocks_all(page).expect("deferred blocks");
        blocks
            .iter()
            .any(|block| block.content.contains("Second deferred timeline"))
            && blocks.iter().any(|block| {
                block
                    .content
                    .contains(&format!("Last consolidated: [[{deferred_day2}]]"))
            })
    };
    check(
        "deferral names the deferred day, advances only the sent day and the next refresh picks up the rest",
        deferred_scope.deferred_dates == vec![deferred_day2.clone()]
            && deferred_confirm_notice == deferred_notice_expected
            && deferred_confirm_line.contains(&format!("1 source day ({deferred_day1})"))
            && deferred_result_notice.contains(&deferred_notice_expected)
            && deferred_second_only
            && deferred_confirm_line2.contains(&format!("1 source day ({deferred_day2})"))
            && deferred_second_written,
        format!(
            "notice={deferred_confirm_notice:?} expected={deferred_notice_expected:?} line={deferred_confirm_line:?} result={deferred_result_notice:?} second_only={deferred_second_only} line2={deferred_confirm_line2:?} written={deferred_second_written}"
        ),
    );

    // ---- Auto mode with a deferred clause ends every sentence with a period ----------------
    let auto_deferred_day1 = (today_date - chrono::Days::new(13))
        .format("%Y-%m-%d")
        .to_string();
    let auto_deferred_day2 = (today_date - chrono::Days::new(12))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open auto deferred store");
        store.ensure_page("Defer Auto").expect("auto deferred page");
        for date in [&auto_deferred_day1, &auto_deferred_day2] {
            let page = store.ensure_journal_page(date).expect("auto deferred day");
            store
                .insert_block(page, None, &format!("[[Defer Auto]] {}", "a".repeat(9000)))
                .expect("auto deferred source");
        }
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.mode","auto"]"#),
    );
    wait_until(|| ai_setting("project_digest", "mode") == json!("auto"));
    driver::call_journal(&QString::from("open_page"), &QString::from("Defer Auto"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Defer Auto"
    });
    driver::settle();
    let auto_deferred_scope = digest_scope_for(root, "Defer Auto", false);
    let auto_deferred_source = auto_deferred_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("auto deferred source id");
    stub.push(
        &json!({
            "tasks": [{"text": "Deferred auto task", "citations": [auto_deferred_source]}]
        })
        .to_string(),
    );
    let _ = stub.request_count();
    let auto_deferred_expected = format!(
        "Refreshed Defer Auto through {auto_deferred_day1}: 1 task created; 1 source day deferred to the next refresh. Ctrl+Z undoes it."
    );
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until_long(|| note() == auto_deferred_expected);
    driver::settle();
    let auto_deferred_note = note();
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.mode","review"]"#),
    );
    wait_until(|| ai_setting("project_digest", "mode") == json!("review"));
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.budget_kib","64"]"#),
    );
    wait_until(|| ai_setting("project_digest", "budget_kib") == json!(64));
    check(
        "auto mode joins the deferred clause with a semicolon before the final period and Ctrl+Z",
        auto_deferred_note == auto_deferred_expected,
        format!("note={auto_deferred_note:?} expected={auto_deferred_expected:?}"),
    );

    // ---- Stale sheet refuses Accept, logs Failure and Refresh again starts a usable sheet ----
    let stale_day = (today_date - chrono::Days::new(15))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open stale store");
        let page = store.ensure_page("Stale Project").expect("stale page");
        store
            .insert_block(page, None, "Stale human note")
            .expect("stale note");
        let journal = store.ensure_journal_page(&stale_day).expect("stale day");
        store
            .insert_block(journal, None, "Worked on [[Stale Project]] before")
            .expect("stale source");
    }
    driver::call_journal(&QString::from("open_page"), &QString::from("Stale Project"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Stale Project"
    });
    driver::settle();
    let stale_scope = digest_scope_for(root, "Stale Project", false);
    let stale_source = stale_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("stale source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Before changes", "citations": [stale_source]}]
        })
        .to_string(),
    );
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    let stale_generation = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| sheet.get("generation").and_then(Value::as_u64))
    .unwrap_or(0);
    driver::click_named(&QString::from("aiSend"), 0);
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open stale store");
        let journal = store
            .journal_page(&stale_day)
            .expect("page")
            .expect("exists");
        let block = store
            .page_blocks_all(journal.id)
            .expect("blocks")
            .into_iter()
            .find(|block| block.content.contains("Stale Project"))
            .expect("stale source block");
        store
            .update_content(block.id, "Worked on [[Stale Project]] after")
            .expect("change source while the provider is in flight");
    }
    wait_until_long(|| {
        serde_json::from_str::<Value>(
            &driver::journal_property(&QString::from("ai_sheet")).to_string(),
        )
        .ok()
        .and_then(|sheet| sheet.get("stale").and_then(Value::as_bool))
            == Some(true)
    });
    driver::settle();
    let stale_sheet: Value = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .unwrap_or(Value::Null);
    let stale_extra = driver::named_text(&QString::from("aiResultExtraAction"), 0).to_string();
    let stale_status = driver::named_text(&QString::from("aiStatus"), 0).to_string();
    let stale_failure_logged = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store.page_by_name("Stale Project").ok().flatten()?;
            store
                .ai_run_log()
                .ok()?
                .into_iter()
                .filter(|row| row.feature == "project_digest" && row.subject_id == Some(page.id))
                .max_by_key(|row| row.id)
        })
        .is_some_and(|row| {
            row.outcome == lognotes_core::RunOutcome::Failure
                && row.billed
                && row.accepted_at.is_none()
        });
    let stale_scope2 = digest_scope_for(root, "Stale Project", false);
    let stale_source2 = stale_scope2
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("stale refreshed source");
    stub.push(
        &json!({
            "timeline": [{"text": "After changes", "citations": [stale_source2]}]
        })
        .to_string(),
    );
    driver::click_named(&QString::from("aiResultExtraAction"), 0);
    wait_until(|| {
        driver::visible(&QString::from("aiConfirmLine"))
            && serde_json::from_str::<Value>(
                &driver::journal_property(&QString::from("ai_sheet")).to_string(),
            )
            .ok()
            .and_then(|sheet| sheet.get("generation").and_then(Value::as_u64))
            .is_some_and(|generation| generation != stale_generation)
    });
    driver::settle();
    let stale_new_generation = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| sheet.get("generation").and_then(Value::as_u64))
    .unwrap_or(0);
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| {
        driver::visible(&QString::from("aiTreeList"))
            && serde_json::from_str::<Value>(
                &driver::journal_property(&QString::from("ai_sheet")).to_string(),
            )
            .ok()
            .and_then(|sheet| {
                sheet
                    .get("generation")
                    .and_then(Value::as_u64)
                    .map(|generation| generation == stale_new_generation)
            })
            .unwrap_or(false)
    });
    driver::settle();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let stale_refreshed_written = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store.page_by_name("Stale Project").ok().flatten()?;
            let blocks = store.page_blocks_all(page.id).ok()?;
            Some(
                blocks
                    .iter()
                    .any(|block| block.content.contains("After changes")),
            )
        })
        .unwrap_or(false);
    check(
        "stale review refuses Accept, logs Failure, and Refresh again carries the new generation through Send and Accept",
        stale_sheet.get("stale").and_then(Value::as_bool) == Some(true)
            && stale_extra == "Refresh again"
            && stale_status == "Nothing was written and Accept is unavailable."
            && stale_failure_logged
            && stale_new_generation != stale_generation
            && stale_refreshed_written,
        format!(
            "stale={:?} extra={stale_extra:?} status={stale_status:?} failure={stale_failure_logged} old_gen={stale_generation} new_gen={stale_new_generation} written={stale_refreshed_written}",
            stale_sheet.get("stale")
        ),
    );

    // ---- Full re-synthesis from a sent result run backs out and sends ----------------------
    let full_result_day = (today_date - chrono::Days::new(17))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open full result store");
        store
            .ensure_page("Full Result Project")
            .expect("full result page");
        let journal = store
            .ensure_journal_page(&full_result_day)
            .expect("full result day");
        store
            .insert_block(journal, None, "Worked on [[Full Result Project]] source")
            .expect("full result source");
    }
    driver::call_journal(
        &QString::from("open_page"),
        &QString::from("Full Result Project"),
    );
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Full Result Project"
    });
    driver::settle();
    let full_result_scope = digest_scope_for(root, "Full Result Project", false);
    let full_result_source = full_result_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("full result source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Incremental result", "citations": [full_result_source]}]
        })
        .to_string(),
    );
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let full_result_generation = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| sheet.get("generation").and_then(Value::as_u64))
    .unwrap_or(0);
    let full_result_action = driver::named_text(&QString::from("aiExtraAction"), 0).to_string();
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let full_result_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let full_result_send = driver::named_text(&QString::from("aiSend"), 0).to_string();
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| {
        driver::visible(&QString::from("aiTreeList"))
            && !driver::visible(&QString::from("aiConfirmLine"))
    });
    driver::settle();
    let full_result_back = driver::visible(&QString::from("aiTreeList"))
        && serde_json::from_str::<Value>(
            &driver::journal_property(&QString::from("ai_sheet")).to_string(),
        )
        .ok()
        .and_then(|sheet| sheet.get("generation").and_then(Value::as_u64))
            == Some(full_result_generation);
    stub.push(
        &json!({
            "timeline": [{"text": "Full result written", "citations": [full_result_source]}]
        })
        .to_string(),
    );
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let full_result_written = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store.page_by_name("Full Result Project").ok().flatten()?;
            let blocks = store.page_blocks_all(page.id).ok()?;
            Some(
                blocks
                    .iter()
                    .any(|block| block.content.contains("Full result written")),
            )
        })
        .unwrap_or(false);
    check(
        "Full re-synthesis from a sent result backs out to the result and then sends and accepts",
        full_result_action == "Full re-synthesis…"
            && full_result_line.starts_with("Sending Full Result Project in full: 1 source day (")
            && full_result_send == "Send full re-synthesis"
            && full_result_back
            && full_result_written,
        format!(
            "action={full_result_action:?} line={full_result_line:?} send={full_result_send:?} back={full_result_back} written={full_result_written}"
        ),
    );

    // ---- Refresh all with calls, one failure and a review sheet ---------------------------
    let batch_day1 = (today_date - chrono::Days::new(19))
        .format("%Y-%m-%d")
        .to_string();
    let batch_day2 = (today_date - chrono::Days::new(18))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open batch store");
        let ready = store.ensure_page("Batch Ready").expect("batch ready page");
        store
            .insert_block(ready, None, "Batch ready note")
            .expect("batch ready note");
        let ready_day = store
            .ensure_journal_page(&batch_day1)
            .expect("batch ready day");
        store
            .insert_block(ready_day, None, "Worked on [[Batch Ready]]")
            .expect("batch ready source");
        let fail = store.ensure_page("Batch Fail").expect("batch fail page");
        store
            .insert_block(fail, None, "Batch fail note")
            .expect("batch fail note");
        let fail_day = store
            .ensure_journal_page(&batch_day2)
            .expect("batch fail day");
        store
            .insert_block(fail_day, None, "Worked on [[Batch Fail]]")
            .expect("batch fail source");
        let ready_id = store
            .page_by_name("Batch Ready")
            .expect("page")
            .expect("exists")
            .id;
        let fail_id = store
            .page_by_name("Batch Fail")
            .expect("page")
            .expect("exists")
            .id;
        lognotes_core::ai::project_digest::set_opt_in_ids(&mut store, &[ready_id, fail_id])
            .expect("batch opt-ins");
    }
    let batch_scope = digest_scope_for(root, "Batch Ready", false);
    let batch_source = batch_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("batch ready source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Batch line", "citations": [batch_source]}]
        })
        .to_string(),
    );
    stub.push_http(401, r#"{"error":{"message":"batch fails"}}"#);
    let _ = stub.request_count();
    driver::call_host(
        &QString::from("startRefreshAllDigest"),
        &QString::from("[]"),
    );
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let batch_confirm_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let batch_send_label = driver::named_text(&QString::from("aiSend"), 0).to_string();
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| {
        serde_json::from_str::<Value>(
            &driver::journal_property(&QString::from("ai_sheet")).to_string(),
        )
        .ok()
        .and_then(|sheet| sheet.pointer("/batch/settled").and_then(Value::as_bool))
            == Some(true)
    });
    driver::settle();
    let batch_sheet: Value = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .unwrap_or(Value::Null);
    let batch_sentence = batch_sheet
        .get("sentence")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let batch_rows = batch_sheet
        .pointer("/batch/rows")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let batch_ready_row = batch_rows.first().cloned().unwrap_or(Value::Null);
    let batch_fail_row = batch_rows.get(1).cloned().unwrap_or(Value::Null);
    let batch_calls = stub.request_count();
    let batch_failure_logged = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let fail_id = store.page_by_name("Batch Fail").ok().flatten()?.id;
            Some(store.ai_run_log().ok()?.into_iter().rev().any(|row| {
                row.feature == "project_digest"
                    && row.subject_id == Some(fail_id)
                    && row.outcome == lognotes_core::RunOutcome::Failure
                    && row.billed
            }))
        })
        .unwrap_or(false);
    let batch_ready_pending = batch_ready_row
        .get("pending_id")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    wait_until(|| {
        let items = ai_feature("project_digest")
            .pointer("/opted_in_projects")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let ready = items.iter().any(|item| {
            item.get("name").and_then(Value::as_str) == Some("Batch Ready")
                && item
                    .get("history")
                    .and_then(Value::as_str)
                    .is_some_and(|line| line.starts_with("Last refresh "))
        });
        let failed = items.iter().any(|item| {
            item.get("name").and_then(Value::as_str) == Some("Batch Fail")
                && item
                    .get("history")
                    .and_then(Value::as_str)
                    .is_some_and(|line| line.ends_with(": failed"))
        });
        ready && failed
    });
    let batch_ready_history = ai_feature("project_digest")
        .pointer("/opted_in_projects")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            items.iter().any(|item| {
                item.get("name").and_then(Value::as_str) == Some("Batch Ready")
                    && item
                        .get("history")
                        .and_then(Value::as_str)
                        .is_some_and(|line| line.starts_with("Last refresh "))
            })
        });
    let batch_fail_history = ai_feature("project_digest")
        .pointer("/opted_in_projects")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            items.iter().any(|item| {
                item.get("name").and_then(Value::as_str) == Some("Batch Fail")
                    && item
                        .get("history")
                        .and_then(Value::as_str)
                        .is_some_and(|line| line.ends_with(": failed"))
            })
        });
    driver::call_host(
        &QString::from("openDigestBatchReview"),
        &QString::from(format!("[{batch_ready_pending}]").as_str()),
    );
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let batch_review_title = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let batch_review_written = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store.page_by_name("Batch Ready").ok().flatten()?;
            let blocks = store.page_blocks_all(page.id).ok()?;
            Some(
                blocks
                    .iter()
                    .any(|block| block.content.contains("Batch line")),
            )
        })
        .unwrap_or(false);
    check(
        "Refresh all calls each project, isolates a failure, logs both and opens the ready pending for review",
        batch_confirm_line.starts_with("Sending 2 requests to ")
            && batch_send_label == "Send 2 requests"
            && batch_calls == 2
            && batch_sentence == "Checked 2 projects: 1 ready to review, 1 failed."
            && batch_ready_row.get("state").and_then(Value::as_str) == Some("ready")
            && batch_ready_row
                .get("result_text")
                .and_then(Value::as_str)
                .is_some_and(|text| text.starts_with("Ready to review · 1 line"))
            && batch_fail_row.get("state").and_then(Value::as_str) == Some("failed")
            && batch_fail_row
                .get("result_text")
                .and_then(Value::as_str)
                .is_some_and(|text| text.starts_with("Failed · "))
            && batch_failure_logged
            && batch_ready_history
            && batch_fail_history
            && batch_review_title == "Project digest · Batch Ready"
            && batch_review_written,
        format!(
            "line={batch_confirm_line:?} send={batch_send_label:?} calls={batch_calls} sentence={batch_sentence:?} ready={batch_ready_row:?} fail={batch_fail_row:?} fail_log={batch_failure_logged} ready_hist={batch_ready_history} fail_hist={batch_fail_history} review_title={batch_review_title:?} review_written={batch_review_written}"
        ),
    );

    // ---- Full from a batch pending sheet closes cleanly and leaves the project schedulable ----
    let batch_full_day = (today_date - chrono::Days::new(28))
        .format("%Y-%m-%d")
        .to_string();
    let batch_full_id = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open batch full store");
        let page = store
            .ensure_page("Batch Pending Full")
            .expect("batch full page");
        store
            .insert_block(page, None, "Batch full human note")
            .expect("batch full note");
        let journal = store
            .ensure_journal_page(&batch_full_day)
            .expect("batch full day");
        store
            .insert_block(journal, None, "Worked on [[Batch Pending Full]]")
            .expect("batch full source");
        let id = store
            .page_by_name("Batch Pending Full")
            .expect("page")
            .expect("exists")
            .id;
        lognotes_core::ai::project_digest::set_opt_in_ids(&mut store, &[id])
            .expect("batch full opt-in");
        id
    };
    let batch_full_scope = digest_scope_for(root, "Batch Pending Full", false);
    let batch_full_source = batch_full_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("batch full source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Batch pending base", "citations": [batch_full_source]}]
        })
        .to_string(),
    );
    let _ = stub.request_count();
    driver::call_host(
        &QString::from("startRefreshAllDigest"),
        &QString::from("[]"),
    );
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| {
        serde_json::from_str::<Value>(
            &driver::journal_property(&QString::from("ai_sheet")).to_string(),
        )
        .ok()
        .and_then(|sheet| sheet.pointer("/batch/settled").and_then(Value::as_bool))
            == Some(true)
    });
    driver::settle();
    let batch_full_pending_id = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .pointer("/batch/rows/0/pending_id")
            .and_then(Value::as_i64)
    })
    .unwrap_or(0);
    driver::call_host(
        &QString::from("openDigestBatchReview"),
        &QString::from(format!("[{batch_full_pending_id}]").as_str()),
    );
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let batch_pending_kind = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("kind")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let batch_full_confirm_kind = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("kind")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    stub.push(
        &json!({
            "timeline": [{"text": "Batch pending full", "citations": [batch_full_source]}]
        })
        .to_string(),
    );
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| {
        let sheet = serde_json::from_str::<Value>(
            &driver::journal_property(&QString::from("ai_sheet")).to_string(),
        )
        .ok();
        sheet.is_some_and(|sheet| {
            sheet.get("mode").and_then(Value::as_str) == Some("result")
                && sheet.get("full").and_then(Value::as_bool) == Some(true)
                && driver::visible(&QString::from("aiTreeList"))
        })
    });
    driver::settle();
    let batch_full_result_sheet: Value = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .unwrap_or(Value::Null);
    let batch_full_result_kind = batch_full_result_sheet
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let batch_full_result_pending = batch_full_result_sheet
        .get("pending_id")
        .and_then(Value::as_i64);
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| {
        !driver::visible(&QString::from("aiTreeList"))
            && !driver::visible(&QString::from("aiConfirmLine"))
    });
    driver::settle();
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.mode","daily"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.time","00:00"]"#),
    );
    wait_until(|| {
        let schedule = ai_setting("project_digest", "schedule");
        schedule.get("mode").and_then(Value::as_str) == Some("daily")
            && schedule.get("time").and_then(Value::as_str) == Some("00:00")
    });
    stub.push(
        &json!({
            "timeline": [{"text": "Batch full scheduled after close", "citations": [batch_full_source]}]
        })
        .to_string(),
    );
    let _ = stub.request_count();
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    driver::settle();
    let batch_full_next_calls = stub.request_count();
    let batch_full_next_pending = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| store.ai_pending_runs().ok())
        .unwrap_or_default()
        .iter()
        .any(|pending| {
            pending.feature == "project_digest" && pending.subject_id == Some(batch_full_id)
        });
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiPendingStrip")));
    driver::click_named(&QString::from("aiPendingStrip"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| {
        !driver::visible(&QString::from("aiTreeList"))
            && ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
    });
    driver::settle();
    check(
        "Full from a batch pending sheet closes cleanly and the next scheduled tick still runs",
        batch_pending_kind == "pending"
            && batch_full_confirm_kind == "manual"
            && batch_full_result_kind == "manual"
            && batch_full_result_pending.is_none()
            && batch_full_next_calls == 1
            && batch_full_next_pending,
        format!(
            "pending_kind={batch_pending_kind:?} confirm_kind={batch_full_confirm_kind:?} result_kind={batch_full_result_kind:?} result_pending={batch_full_result_pending:?} next_calls={batch_full_next_calls} next_pending={batch_full_next_pending}"
        ),
    );

    // ---- Scheduled due runs: review pending, slot consumption, auto, backoff, purge, expiry --
    let seed_scheduled = |name: &str, offset: u64| -> (i64, String, String) {
        let date = (today_date - chrono::Days::new(offset))
            .format("%Y-%m-%d")
            .to_string();
        let mut store = Store::open(root.join("lognotes.db")).expect("open scheduled store");
        let page = store.ensure_page(name).expect("scheduled page");
        store
            .insert_block(page, None, &format!("{name} human note"))
            .expect("scheduled note");
        let journal = store.ensure_journal_page(&date).expect("scheduled day");
        store
            .insert_block(journal, None, &format!("Worked on [[{name}]]"))
            .expect("scheduled source");
        (page, date, name.to_string())
    };
    let (scheduled_id, _scheduled_day, _) = seed_scheduled("Scheduled Project", 23);
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.mode","daily"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.time","00:00"]"#),
    );
    wait_until(|| {
        let schedule = ai_setting("project_digest", "schedule");
        schedule.get("mode").and_then(Value::as_str) == Some("daily")
            && schedule.get("time").and_then(Value::as_str) == Some("00:00")
    });
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("scheduled opt-in store");
        lognotes_core::ai::project_digest::set_opt_in_ids(&mut store, &[scheduled_id])
            .expect("scheduled opt-ins");
    }
    let scheduled_scope = digest_scope_for(root, "Scheduled Project", false);
    let scheduled_source = scheduled_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("scheduled source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Scheduled first line", "citations": [scheduled_source]}]
        })
        .to_string(),
    );
    let _ = stub.request_count();
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    driver::settle();
    let scheduled_pending_label = ai_state()
        .pointer("/pending_runs/0/label")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let scheduled_no_sheet = !driver::visible(&QString::from("aiTreeList"))
        && !driver::visible(&QString::from("aiConfirmLine"));
    let scheduled_logged = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let row = store
                .ai_run_log()
                .ok()?
                .into_iter()
                .rev()
                .find(|row| {
                    row.feature == "project_digest"
                        && row.subject_id == Some(scheduled_id)
                        && row.outcome == lognotes_core::RunOutcome::Success
                })?
                .clone();
            let pending = store.ai_pending_runs().ok()?.into_iter().find(|pending| {
                pending.feature == "project_digest" && pending.subject_id == Some(scheduled_id)
            })?;
            Some((
                row.schedule_period == Some(today.clone()) && row.billed,
                pending.run_id == row.id,
            ))
        })
        .unwrap_or((false, false));
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiPendingStrip")));
    let scheduled_strip = driver::named_text(&QString::from("aiPendingStripLabel"), 0).to_string();
    driver::click_named(&QString::from("aiPendingStrip"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let scheduled_sheet_title = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(0));
    driver::settle();
    let scheduled_accepted =
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                    row.feature == "project_digest" && row.subject_id == Some(scheduled_id)
                })
            })
            .is_some_and(|row| row.accepted_at.is_some() && row.complete == Some(true));
    let _ = stub.request_count();
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    driver::wait_ms(400);
    let scheduled_consumed = stub.request_count() == 0
        && ai_state().get("pending_total").and_then(Value::as_u64) == Some(0);
    check(
        "a scheduled daily run prepares one pending sheet for the slot, accepts it and consumes the slot",
        scheduled_pending_label == "Project digest · Scheduled Project"
            && scheduled_no_sheet
            && scheduled_logged == (true, true)
            && scheduled_strip == "AI · Project digest is ready to review"
            && scheduled_sheet_title == "Project digest · Scheduled Project"
            && scheduled_accepted
            && scheduled_consumed,
        format!(
            "label={scheduled_pending_label:?} no_sheet={scheduled_no_sheet} logged={scheduled_logged:?} strip={scheduled_strip:?} title={scheduled_sheet_title:?} accepted={scheduled_accepted} consumed={scheduled_consumed}"
        ),
    );

    // ---- Full from a scheduled pending sheet closes cleanly and later slots still run ----
    let (scheduled_full_id, _scheduled_full_day, _) = seed_scheduled("Scheduled Pending Full", 29);
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("scheduled full opt-in store");
        lognotes_core::ai::project_digest::set_opt_in_ids(&mut store, &[scheduled_full_id])
            .expect("scheduled full opt-ins");
    }
    let scheduled_full_scope = digest_scope_for(root, "Scheduled Pending Full", false);
    let scheduled_full_source = scheduled_full_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("scheduled full source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Scheduled pending base", "citations": [scheduled_full_source]}]
        })
        .to_string(),
    );
    let _ = stub.request_count();
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    driver::settle();
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiPendingStrip")));
    driver::click_named(&QString::from("aiPendingStrip"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let scheduled_pending_kind = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("kind")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let scheduled_full_confirm_kind = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("kind")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    stub.push(
        &json!({
            "timeline": [{"text": "Scheduled pending full", "citations": [scheduled_full_source]}]
        })
        .to_string(),
    );
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| {
        let sheet = serde_json::from_str::<Value>(
            &driver::journal_property(&QString::from("ai_sheet")).to_string(),
        )
        .ok();
        sheet.is_some_and(|sheet| {
            sheet.get("mode").and_then(Value::as_str) == Some("result")
                && sheet.get("full").and_then(Value::as_bool) == Some(true)
                && driver::visible(&QString::from("aiTreeList"))
        })
    });
    driver::settle();
    let scheduled_full_result_sheet: Value = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .unwrap_or(Value::Null);
    let scheduled_full_result_kind = scheduled_full_result_sheet
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let scheduled_full_result_pending = scheduled_full_result_sheet
        .get("pending_id")
        .and_then(Value::as_i64);
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| {
        !driver::visible(&QString::from("aiTreeList"))
            && !driver::visible(&QString::from("aiConfirmLine"))
    });
    driver::settle();
    // A weekly slot is a different key from the consumed daily slot, so the tick must run even
    // in the same session and on the same local day.
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.mode","weekly"]"#),
    );
    wait_until(|| {
        ai_setting("project_digest", "schedule")
            .get("mode")
            .and_then(Value::as_str)
            == Some("weekly")
    });
    stub.push(
        &json!({
            "timeline": [{"text": "Scheduled full next weekly", "citations": [scheduled_full_source]}]
        })
        .to_string(),
    );
    let _ = stub.request_count();
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    driver::settle();
    let scheduled_full_next_calls = stub.request_count();
    let scheduled_full_next_pending = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| store.ai_pending_runs().ok())
        .unwrap_or_default()
        .iter()
        .any(|pending| {
            pending.feature == "project_digest" && pending.subject_id == Some(scheduled_full_id)
        });
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiPendingStrip")));
    driver::click_named(&QString::from("aiPendingStrip"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| {
        !driver::visible(&QString::from("aiTreeList"))
            && ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
    });
    driver::settle();
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.mode","daily"]"#),
    );
    wait_until(|| {
        ai_setting("project_digest", "schedule")
            .get("mode")
            .and_then(Value::as_str)
            == Some("daily")
    });
    check(
        "Full from a scheduled pending sheet closes cleanly and the next scheduled slot still runs",
        scheduled_pending_kind == "pending"
            && scheduled_full_confirm_kind == "manual"
            && scheduled_full_result_kind == "manual"
            && scheduled_full_result_pending.is_none()
            && scheduled_full_next_calls == 1
            && scheduled_full_next_pending,
        format!(
            "pending_kind={scheduled_pending_kind:?} confirm_kind={scheduled_full_confirm_kind:?} result_kind={scheduled_full_result_kind:?} result_pending={scheduled_full_result_pending:?} next_calls={scheduled_full_next_calls} next_pending={scheduled_full_next_pending}"
        ),
    );

    // Scheduled auto mode applies behind the scenes without a pending sheet.
    let (scheduled_auto_id, _, _) = seed_scheduled("Scheduled Auto", 24);
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.mode","auto"]"#),
    );
    wait_until(|| ai_setting("project_digest", "mode") == json!("auto"));
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("scheduled auto opt-in store");
        lognotes_core::ai::project_digest::set_opt_in_ids(&mut store, &[scheduled_auto_id])
            .expect("scheduled auto opt-ins");
    }
    let scheduled_auto_scope = digest_scope_for(root, "Scheduled Auto", false);
    let scheduled_auto_source = scheduled_auto_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("scheduled auto source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Scheduled auto line", "citations": [scheduled_auto_source]}]
        })
        .to_string(),
    );
    let _ = stub.request_count();
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                Some(store.ai_run_log().ok()?.into_iter().any(|row| {
                    row.feature == "project_digest"
                        && row.subject_id == Some(scheduled_auto_id)
                        && row.outcome == lognotes_core::RunOutcome::Success
                        && row.accepted_at.is_some()
                }))
            })
            .unwrap_or(false)
    });
    driver::settle();
    let scheduled_auto_written = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let blocks = store.page_blocks_all(scheduled_auto_id).ok()?;
            Some(
                blocks
                    .iter()
                    .any(|block| block.content.contains("Scheduled auto line")),
            )
        })
        .unwrap_or(false);
    let scheduled_auto_pending = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| store.ai_pending_runs().ok())
        .unwrap_or_default()
        .iter()
        .any(|pending| pending.subject_id == Some(scheduled_auto_id));
    let scheduled_auto_sheet = driver::visible(&QString::from("aiTreeList"))
        || driver::visible(&QString::from("aiConfirmLine"));
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.mode","review"]"#),
    );
    wait_until(|| ai_setting("project_digest", "mode") == json!("review"));
    check(
        "a scheduled auto run applies behind the scenes without a pending sheet",
        scheduled_auto_written && !scheduled_auto_pending && !scheduled_auto_sheet,
        format!(
            "written={scheduled_auto_written} pending={scheduled_auto_pending} sheet={scheduled_auto_sheet}"
        ),
    );

    // A scheduled failure logs Failure, writes no pending and backs off the next tick.
    let (backoff_id, _, _) = seed_scheduled("Backoff Project", 25);
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("backoff opt-in store");
        lognotes_core::ai::project_digest::set_opt_in_ids(&mut store, &[backoff_id])
            .expect("backoff opt-ins");
    }
    let _ = stub.request_count();
    stub.push_http(401, r#"{"error":{"message":"scheduled fails"}}"#);
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                Some(store.ai_run_log().ok()?.into_iter().any(|row| {
                    row.feature == "project_digest"
                        && row.subject_id == Some(backoff_id)
                        && row.outcome == lognotes_core::RunOutcome::Failure
                        && row.billed
                }))
            })
            .unwrap_or(false)
    });
    driver::settle();
    let backoff_first_calls = stub.request_count();
    let backoff_pending = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| store.ai_pending_runs().ok())
        .unwrap_or_default()
        .iter()
        .any(|pending| pending.subject_id == Some(backoff_id));
    let _ = stub.request_count();
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    driver::wait_ms(400);
    let backoff_retry_calls = stub.request_count();
    let backoff_rows = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| store.ai_run_log().ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|row| row.feature == "project_digest" && row.subject_id == Some(backoff_id))
        .count();
    wait_until(|| {
        ai_feature("project_digest")
            .pointer("/opted_in_projects")
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items.iter().any(|item| {
                    item.get("name").and_then(Value::as_str) == Some("Backoff Project")
                        && item
                            .get("history")
                            .and_then(Value::as_str)
                            .is_some_and(|line| line.ends_with(": failed"))
                })
            })
    });
    check(
        "a scheduled failure logs Failure, prepares no pending and backs off the next tick",
        backoff_first_calls == 1
            && !backoff_pending
            && backoff_retry_calls == 0
            && backoff_rows == 1,
        format!(
            "first={backoff_first_calls} pending={backoff_pending} retry={backoff_retry_calls} rows={backoff_rows}"
        ),
    );

    // Turning the feature off with a pending project digest purges it with the shared modal.
    let (purge_id, _, _) = seed_scheduled("Purge Project", 26);
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("purge opt-in store");
        lognotes_core::ai::project_digest::set_opt_in_ids(&mut store, &[purge_id])
            .expect("purge opt-ins");
    }
    let purge_scope = digest_scope_for(root, "Purge Project", false);
    let purge_source = purge_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("purge source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Purge pending line", "citations": [purge_source]}]
        })
        .to_string(),
    );
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    driver::settle();
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 600.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSwitch_project_digest"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    let purge_body = driver::named_text(&QString::from("aiPurgeBody"), 0).to_string();
    driver::click_named(&QString::from("aiPurgeCancel"), 0);
    driver::settle();
    let purge_kept = ai_feature("project_digest")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true)
        && ai_state().get("pending_total").and_then(Value::as_u64) == Some(1);
    driver::click_named(&QString::from("aiFeatureSwitch_project_digest"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    driver::click_named(&QString::from("aiPurgeConfirm"), 0);
    wait_until(|| {
        ai_feature("project_digest")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(false)
            && ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
    });
    driver::settle();
    let purge_purged = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let pending_left = store
                .ai_pending_runs()
                .ok()?
                .iter()
                .any(|pending| pending.subject_id == Some(purge_id));
            let purged_row = store.ai_run_log().ok()?.into_iter().rev().any(|row| {
                row.feature == "project_digest"
                    && row.subject_id == Some(purge_id)
                    && row.outcome == lognotes_core::RunOutcome::Purged
            });
            Some(!pending_left && purged_row)
        })
        .unwrap_or(false);
    driver::click_named(&QString::from("aiFeatureSwitch_project_digest"), 0);
    wait_until(|| {
        ai_feature("project_digest")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    wait_until(|| !driver::visible(&QString::from("aiBackButton")));
    driver::close_settings();
    driver::settle();
    check(
        "turning Project digest off purges its pending sheet behind the shared modal and logs purged",
        purge_body
            == "1 unreviewed result from Project digest will be deleted. Your notes, accepted results and run history stay."
            && purge_kept
            && purge_purged,
        format!("body={purge_body:?} kept={purge_kept} purged={purge_purged}"),
    );

    // Expiry transitions the unaccepted success row and clears the pending sheet.
    let (expiry_id, _, _) = seed_scheduled("Expiry Project", 27);
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("expiry opt-in store");
        lognotes_core::ai::project_digest::set_opt_in_ids(&mut store, &[expiry_id])
            .expect("expiry opt-ins");
    }
    let expiry_scope = digest_scope_for(root, "Expiry Project", false);
    let expiry_source = expiry_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("expiry source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Expiry pending line", "citations": [expiry_source]}]
        })
        .to_string(),
    );
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    driver::settle();
    let future = (chrono::Local::now().with_timezone(&chrono::Utc) + chrono::Duration::days(8))
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let expiry_result = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|mut store| {
            let expired = store.expire_ai_pending(&future).ok()?;
            let pending_left = store
                .ai_pending_runs()
                .ok()?
                .iter()
                .any(|pending| pending.subject_id == Some(expiry_id));
            let expired_row = store.ai_run_log().ok()?.into_iter().any(|row| {
                row.feature == "project_digest"
                    && row.subject_id == Some(expiry_id)
                    && row.outcome == lognotes_core::RunOutcome::Expired
            });
            Some((expired, !pending_left, expired_row))
        })
        .unwrap_or((0, false, false));
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.mode","manual"]"#),
    );
    wait_until(|| {
        ai_setting("project_digest", "schedule")
            .get("mode")
            .and_then(Value::as_str)
            == Some("manual")
    });
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(0));
    driver::settle();
    check(
        "expiring a pending project digest logs expired and clears the pending sheet",
        expiry_result == (1, true, true),
        format!("expired={expiry_result:?}"),
    );

    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.day","mon"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.time","08:00"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.mode","review"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.budget_kib","64"]"#),
    );
    wait_until(|| {
        let schedule = ai_setting("project_digest", "schedule");
        schedule.get("mode").and_then(Value::as_str) == Some("manual")
            && schedule.get("time").and_then(Value::as_str) == Some("08:00")
            && ai_setting("project_digest", "mode") == json!("review")
            && ai_setting("project_digest", "budget_kib") == json!(64)
    });
    // Turn the feature off and restore the provider config.
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.enabled","false"]"#),
    );
    wait_until(|| {
        ai_feature("project_digest")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(false)
    });
    driver::settle();
    let hidden_off = !driver::visible(&QString::from("projectDigestRefreshButton"));
    check(
        "turning Project digest off hides the page header entry",
        hidden_off,
        format!("hidden={hidden_off}"),
    );
    if driver::visible(&QString::from("aiBackButton")) {
        driver::click_named(&QString::from("aiBackButton"), 0);
        driver::settle();
    }
    driver::close_settings();
    driver::settle();
    // Remove the pages and journal blocks this scenario seeded so the later remote-work and
    // navigation statistics read the same graph they did before it.
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open cleanup store");
        let owned_pages = [
            "Digest Project",
            "Empty Digest",
            "Auto Digest",
            "Tiny Budget",
            "Clear Brief Project",
            "Duplicate Digest",
            "Full Budget",
            "Deferred Project",
            "Defer Auto",
            "Stale Project",
            "Full Result Project",
            "Batch Ready",
            "Batch Fail",
            "Batch Pending Full",
            "Scheduled Project",
            "Scheduled Pending Full",
            "Scheduled Auto",
            "Backoff Project",
            "Purge Project",
            "Expiry Project",
        ];
        let pages = store.pages().expect("pages");
        for page in pages
            .iter()
            .filter(|page| page.kind == lognotes_core::PageKind::Journal)
        {
            let blocks = store.page_blocks_all(page.id).expect("blocks");
            for block in blocks
                .into_iter()
                .filter(|block| owned_pages.iter().any(|name| block.content.contains(name)))
            {
                if store.page_of_block(block.id).is_ok() {
                    let _ = store.delete_block(block.id);
                }
            }
        }
        for name in owned_pages {
            if let Ok(Some(page)) = store.page_by_name(name) {
                let _ = store.delete_page(page.id);
            }
        }
        let _ = store.set_setting("ai.feature.project_digest.projects", "[]");
    }
    let _ = std::fs::remove_file(&config_path);
    if saved_config.exists() {
        let _ = std::fs::rename(&saved_config, &config_path);
    }
}

fn start_day_close_stub() -> DayCloseStub {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind the day close stub");
    let port = listener.local_addr().expect("the stub's address").port();
    let (tx, seen) = std::sync::mpsc::channel();
    let replies = std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new()));
    let replies_thread = std::sync::Arc::clone(&replies);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.expect("the day close request");
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(10)))
                .expect("a read timeout");
            let request = read_http_request(&mut stream);
            // Record the request before waiting on the reply, so the test can assert exactly one call.
            let _ = tx.send(request);
            let reply = replies_thread
                .lock()
                .expect("stub replies")
                .pop_front()
                .unwrap_or_else(|| DayCloseReply::Chat("{}".to_string()));
            std::thread::sleep(std::time::Duration::from_millis(500));
            match reply {
                DayCloseReply::Close => {
                    drop(stream);
                }
                DayCloseReply::Http { status, body } => {
                    let reason = match status {
                        200 => "OK",
                        401 => "Unauthorized",
                        _ => "Error",
                    };
                    write!(
                        stream,
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .expect("the day close reply");
                    stream.flush().expect("flush");
                }
                DayCloseReply::Chat(content) => {
                    let body = json!({"choices": [{"message": {"content": content}}]}).to_string();
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .expect("the day close reply");
                    stream.flush().expect("flush");
                }
            }
        }
    });
    DayCloseStub {
        port,
        seen,
        replies,
    }
}

fn day_close_title(date: &str) -> String {
    use chrono::Datelike;
    let parsed = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").expect("a day close date");
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "Day close · {} {} {}",
        parsed.day(),
        months[(parsed.month() - 1) as usize],
        parsed.year()
    )
}

fn shortcuts_has_close_line() -> bool {
    for index in 0..80 {
        if driver::named_text(&QString::from("shortcutsText"), index)
            .to_string()
            .contains("Close the day of the block you are in")
        {
            return true;
        }
    }
    false
}

fn slash_menu_offers_close() -> bool {
    if !driver::visible(&QString::from("slashMenu")) {
        return false;
    }
    for index in 0..16 {
        let name = driver::accessible(&QString::from("slashRow"), index, &QString::from("name"))
            .to_string();
        if name == "Close the day" {
            return true;
        }
        if name.is_empty() || name == "<no item>" {
            break;
        }
    }
    false
}

struct DumpStub {
    port: u16,
    seen: std::sync::mpsc::Receiver<String>,
}

fn start_dump_stub() -> DumpStub {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind the dump stub");
    let port = listener.local_addr().expect("the stub's address").port();
    let (tx, seen) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().expect("the dump request");
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(10)))
                .expect("a read timeout");
            let request = read_http_request(&mut stream);
            let content = r#"{"children":[{"text":"call the dentist","marker":"TODO","scheduled":"2026-12-01","children":[{"text":"book the appointment"}]}]}"#;
            let body = json!({"choices": [{"message": {"content": content}}]}).to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .expect("the reply");
            stream.flush().expect("flush");
            let _ = tx.send(request);
        }
    });
    DumpStub { port, seen }
}

fn write_dump_config(root: &std::path::Path, port: u16) {
    let config = json!({
        "base_url": format!("http://127.0.0.1:{port}"),
        "model": "livetest",
        "headers": {"Authorization": "Bearer livetest"},
        "session": {"header": "x-opencode-session", "id": "livetest"}
    });
    std::fs::write(root.join("lognotes-ai.json"), config.to_string())
        .expect("write the AI settings");
}

fn read_http_request(stream: &mut TcpStream) -> String {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    let body_start = loop {
        let read = stream.read(&mut chunk).expect("the request headers");
        assert!(read > 0, "the client closed before the headers ended");
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break position + 4;
        }
    };

    let head = String::from_utf8_lossy(&buffer[..body_start]).to_string();
    let length = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())?
        })
        .unwrap_or(0);

    while buffer.len() < body_start + length {
        let read = stream.read(&mut chunk).expect("the request body");
        assert!(read > 0, "the client closed before the body ended");
        buffer.extend_from_slice(&chunk[..read]);
    }
    String::from_utf8_lossy(&buffer).into_owned()
}

/// The other half of the contract: a database that will not open must show the error pane, not an
/// empty journal.
pub fn run_error() -> ! {
    driver::capture_messages();
    let root = std::env::temp_dir().join("lognotes-livetest-error");
    let shots = root.join("shots");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&shots).expect("create the error-mode directory");

    // A directory where the database file should be: SQLite cannot open it, and no amount of
    // scrolling can make it work.
    let broken = root.join("lognotes.db");
    std::fs::create_dir_all(&broken).expect("create the unopenable path");
    crate::journal::set_database_path(broken);

    let _app = QGuiApplication::new();
    let mut engine = QQmlApplicationEngine::new();
    let attached = match engine.as_mut() {
        Some(mut engine) => {
            engine.as_mut().load(&QUrl::from(MAIN_QML));
            // Not `settle()`: it reads the model through the attached root, and there is none yet.
            driver::wait_ms(900);
            driver::attach(&engine)
        }
        None => false,
    };
    assert!(attached, "the QML window did not load");

    let error = driver::journal_error().to_string();
    let ready = driver::journal_ready();
    let shot = shots.join("error.png");
    driver::save_png(&QString::from(shot.to_string_lossy().as_ref()));

    let mut failures = 0;
    let mut check = |label: &str, ok: bool, detail: String| {
        println!("{} {label}: {detail}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            failures += 1;
        }
    };
    check(
        "an unopenable database reports an error",
        !error.is_empty(),
        format!("error={error:?}"),
    );
    check("the column stays hidden", !ready, format!("ready={ready}"));
    check(
        "no rows were rendered",
        driver::row_count() == 0,
        format!("rows={}", driver::row_count()),
    );
    check_qml_diagnostics(&mut check);
    println!(
        "{} (screenshot {})",
        if failures == 0 {
            "error path verified"
        } else {
            "error path FAILED"
        },
        shot.display()
    );
    std::process::exit(if failures == 0 { 0 } else { 1 });
}
/// A fresh window and store for the navigation-history scenarios: session back and forward, what counts
/// as a step, the flush on leave, and the caret on return. Reached with `--livetest-navigation`.
pub fn run_navigation() -> ! {
    driver::capture_messages();
    let root = std::env::temp_dir().join("lognotes-livetest-navigation");
    let shots = root.join("shots");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&shots).expect("create the navigation directory");
    let database = root.join("lognotes.db");

    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let (doomed_target, fold_parent, canvas_block) = {
        let mut store = Store::open(&database).expect("seed the navigation store");
        let journal = store.ensure_journal_page(&today).expect("today");
        store
            .insert_block(journal, None, "journal origin")
            .expect("a journal block");
        store
            .insert_block(journal, None, "to [[Nav A]]")
            .expect("the journal link");
        for index in 0..60 {
            store
                .insert_block(journal, None, &format!("journal filler {index}"))
                .expect("a filler block");
        }

        // The board exists before a link names it: a link to a board must find the board, not
        // create a plain page that could never become one.
        store.create_board("Board Trip").expect("the board");

        let page = store.ensure_page("Nav A").expect("page A");
        store.insert_block(page, None, "alpha origin").expect("A0");
        store.insert_block(page, None, "[[Nav B]]").expect("A1");
        store.insert_block(page, None, "alpha tail").expect("A2");
        store
            .insert_block(page, None, "[[Board Trip]]")
            .expect("A3");

        let page = store.ensure_page("Nav B").expect("page B");
        store.insert_block(page, None, "beta origin").expect("B0");
        store.insert_block(page, None, "[[Nav C]]").expect("B1");
        store.insert_block(page, None, "[[Nav D]]").expect("B2");

        let page = store.ensure_page("Nav C").expect("page C");
        store.insert_block(page, None, "gamma origin").expect("C0");

        let page = store.ensure_page("Nav D").expect("page D");
        store.insert_block(page, None, "delta origin").expect("D0");

        let page = store.ensure_page("Doomed").expect("the doomed page");
        store
            .insert_block(page, None, "doomed first")
            .expect("the surviving block");
        let doomed_target = store
            .insert_block(page, None, "doomed target")
            .expect("the block that disappears");

        let page = store.ensure_page("Fold Parent").expect("the folded page");
        let parent = store
            .insert_block(page, None, "fold parent")
            .expect("the parent");
        let child = store
            .insert_block(page, None, "fold child")
            .expect("the child");
        store.indent(child).expect("indent the child");

        let page = store
            .ensure_page("History Dead")
            .expect("the page the history test deletes");
        store
            .insert_block(page, None, "history dead block")
            .expect("a block");
        for name in ["Skip X", "Skip Y", "Visit A", "Visit B"] {
            let page = store.ensure_page(name).expect("a history page");
            store
                .insert_block(page, None, "history block")
                .expect("a block");
        }

        let source = store.ensure_page("Card Source").expect("the card's page");
        let canvas_block = store
            .insert_block(source, None, "canvas target")
            .expect("the card's block");

        (doomed_target, parent, canvas_block)
    };
    crate::journal::set_database_path(database.clone());

    let _app = QGuiApplication::new();
    let mut engine = QQmlApplicationEngine::new();
    let attached = match engine.as_mut() {
        Some(mut engine) => {
            engine.as_mut().load(&QUrl::from(MAIN_QML));
            driver::wait_ms(900);
            driver::attach(&engine)
        }
        None => false,
    };
    assert!(attached, "the QML window did not load");

    let mut failures = 0u32;
    let mut check = |label: &str, ok: bool, detail: String| {
        println!("{} {label}: {detail}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            failures += 1;
        }
    };
    let shot = |name: &str| {
        let path = shots.join(format!("{name}.png"));
        let saved = driver::save_png(&QString::from(path.to_string_lossy().as_ref()));
        println!(
            "shot {name}: {} ({})",
            if saved { "ok" } else { "FAILED" },
            path.display()
        );
    };
    let view = || driver::journal_property(&QString::from("view")).to_string();
    let page = || driver::journal_property(&QString::from("page_name")).to_string();
    let can_back = || driver::named_bool(&QString::from("mainWindow"), &QString::from("canGoBack"));
    let can_forward =
        || driver::named_bool(&QString::from("mainWindow"), &QString::from("canGoForward"));
    let back = || driver::press_key(key::LEFT, modifier::ALT);
    let forward = || driver::press_key(key::RIGHT, modifier::ALT);
    let wait_view = |wanted: &str| {
        wait_until(|| driver::journal_property(&QString::from("view")).to_string() == wanted)
    };
    let wait_page = |wanted: &str| {
        wait_until(|| driver::journal_property(&QString::from("page_name")).to_string() == wanted)
    };

    shot("01-navigation-open");
    // Scenario: navigation-history / History is session state with a fixed cap / A new launch starts empty
    check(
        "the navigation scenario starts in the journal with empty history",
        view() == "journal"
            && !can_back()
            && !can_forward()
            && !driver::named_bool(&QString::from("backButton"), &QString::from("enabled"))
            && !driver::named_bool(&QString::from("forwardButton"), &QString::from("enabled")),
        format!(
            "view={} back={} forward={}",
            view(),
            can_back(),
            can_forward()
        ),
    );

    // Scenario: navigation-history / A destination change is the only history step / Back at the origin is a no-op
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::type_text(&QString::from(" kept"));
    let typed = driver::editor_text(0).to_string();
    // Scenario: keyboard-shortcuts / Back and Forward are window shortcuts / Alt+Left works inside an editor
    back();
    driver::wait_ms(150);
    check(
        "Back at the origin keeps focus and text",
        view() == "journal"
            && driver::focus_name().to_string() == "blockEditor"
            && typed.ends_with(" kept")
            && driver::editor_text(0).to_string() == typed,
        format!(
            "view={} focus={} editor={:?}",
            view(),
            driver::focus_name(),
            driver::editor_text(0).to_string()
        ),
    );
    driver::settle();

    let journal_to_page = driver::click_link(1);
    wait_page("Nav A");
    driver::settle();
    check(
        "a journal link opens its page and records the journal",
        journal_to_page && view() == "page" && page() == "Nav A" && can_back() && !can_forward(),
        format!(
            "clicked={journal_to_page} view={} page={} back={}",
            view(),
            page(),
            can_back()
        ),
    );

    // Put the caret on A's last block, so returning to A can prove it lands there rather than on row 0.
    driver::click_block(2);
    wait_until(|| driver::focus_name().to_string() == "blockEditor");
    driver::click_link(1);
    wait_page("Nav B");
    driver::settle();
    driver::click_link(1);
    wait_page("Nav C");
    driver::settle();
    shot("02-navigation-c");

    back();
    wait_page("Nav B");
    driver::settle();
    back();
    wait_page("Nav A");
    driver::settle();
    // Scenario: navigation-history / An entry restores its destination and caret / Back returns to the origin block
    check(
        "Back returns to the origin block",
        view() == "page"
            && page() == "Nav A"
            && driver::focus_name().to_string() == "blockEditor"
            && driver::editor_text(2).to_string() == "alpha tail",
        format!(
            "view={} page={} focus={} editor={:?}",
            view(),
            page(),
            driver::focus_name(),
            driver::editor_text(2).to_string()
        ),
    );

    forward();
    wait_page("Nav B");
    driver::settle();
    forward();
    wait_page("Nav C");
    driver::settle();
    // Scenario: navigation-history / An entry restores its destination and caret / A chain walks back and forward
    check(
        "Back twice and Forward twice walk B, A, B, C",
        page() == "Nav C" && view() == "page",
        format!("view={} page={}", view(), page()),
    );

    back();
    wait_page("Nav B");
    driver::settle();
    let to_d = driver::click_link(2);
    wait_page("Nav D");
    driver::settle();
    // Scenario: navigation-history / A destination change is the only history step / A new navigation clears Forward
    check(
        "a new navigation clears Forward, so it becomes a no-op",
        to_d && page() == "Nav D" && !can_forward(),
        format!("to_d={to_d} page={} forward={}", page(), can_forward()),
    );
    forward();
    driver::wait_ms(200);
    check(
        "Forward after the new navigation leaves the view alone",
        page() == "Nav D" && view() == "page",
        format!("view={} page={}", view(), page()),
    );

    // Scenario: sidebar-navigation / The pinned destinations include Back and Forward / The controls follow their stacks
    check(
        "the sidebar Back and Forward follow the stacks",
        driver::named_bool(&QString::from("backButton"), &QString::from("enabled"))
            && !driver::named_bool(&QString::from("forwardButton"), &QString::from("enabled")),
        format!(
            "back={} forward={}",
            driver::named_bool(&QString::from("backButton"), &QString::from("enabled")),
            driver::named_bool(&QString::from("forwardButton"), &QString::from("enabled"))
        ),
    );
    let click_back = driver::click_named(&QString::from("backButton"), 0);
    wait_page("Nav B");
    driver::settle();
    // Scenario: sidebar-navigation / The pinned destinations include Back and Forward / The Back control matches the shortcut
    check(
        "the Back control does what Alt+Left does",
        click_back && page() == "Nav B" && can_forward(),
        format!(
            "clicked={click_back} page={} forward={}",
            page(),
            can_forward()
        ),
    );
    let click_forward = driver::click_named(&QString::from("forwardButton"), 0);
    wait_page("Nav D");
    driver::settle();
    check(
        "the Forward control does what Alt+Right does",
        click_forward && page() == "Nav D" && !can_forward(),
        format!(
            "clicked={click_forward} page={} forward={}",
            page(),
            can_forward()
        ),
    );

    // Alt+Right with focus on a sidebar control, not in a block editor.
    back();
    wait_page("Nav B");
    driver::settle();
    forward();
    wait_page("Nav D");
    driver::settle();
    // Scenario: keyboard-shortcuts / Back and Forward are window shortcuts / Alt+Right works outside an editor
    check(
        "Alt+Right works outside an editor",
        page() == "Nav D" && !can_forward(),
        format!("page={} forward={}", page(), can_forward()),
    );

    // Unsaved text: type and leave before the 250 ms debounce fires.
    back();
    wait_page("Nav B");
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::type_text(&QString::from(" unsaved"));
    let typed = driver::editor_text(0).to_string();
    back();
    wait_page("Nav A");
    driver::settle();
    forward();
    wait_page("Nav B");
    driver::settle();
    // Scenario: navigation-history / Leaving a destination writes before the view changes / Unsaved text survives Back then Forward
    check(
        "unsaved text survives Back then Forward",
        typed.ends_with(" unsaved")
            && driver::editor_text(0).to_string().ends_with(" unsaved")
            && page_blocks(&root, "Nav B")
                .iter()
                .any(|block| block.ends_with(" unsaved")),
        format!(
            "typed={typed:?} editor={:?} stored={:?}",
            driver::editor_text(0).to_string(),
            page_blocks(&root, "Nav B")
        ),
    );

    // Journal and a day: the chunk and the visible place come back.
    driver::click_named(&QString::from("journalButton"), 0);
    wait_view("journal");
    driver::settle();
    for _ in 0..4 {
        driver::scroll_to_end();
        driver::wait_ms(300);
    }
    driver::settle();
    driver::scroll_to_end();
    driver::wait_ms(150);
    let loaded_before = driver::journal_property(&QString::from("loaded_days"))
        .to_string()
        .parse::<i32>()
        .unwrap_or(0);
    let y_before = driver::named_string(&QString::from("column"), &QString::from("contentY"))
        .to_string()
        .parse::<f64>()
        .unwrap_or(0.0);
    let content_height =
        driver::named_string(&QString::from("column"), &QString::from("contentHeight")).to_string();
    let view_height =
        driver::named_string(&QString::from("column"), &QString::from("height")).to_string();
    driver::click_named(&QString::from("dateButton"), 0);
    wait_until(|| driver::visible(&QString::from("datePopupContent")));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_view("page");
    driver::settle();
    back();
    wait_view("journal");
    driver::settle();
    let loaded_after = driver::journal_property(&QString::from("loaded_days"))
        .to_string()
        .parse::<i32>()
        .unwrap_or(0);
    let y_after = driver::named_string(&QString::from("column"), &QString::from("contentY"))
        .to_string()
        .parse::<f64>()
        .unwrap_or(0.0);
    // The journal's loaded chunk and visible place are part of the entry, not just its version.
    check(
        "Back to the journal keeps the loaded chunk and the visible place",
        loaded_after >= loaded_before
            && loaded_before > 14
            && y_before > 0.0
            && y_after > 0.0
            && (y_after - y_before).abs() < 200.0
            && driver::focus_name().to_string() == "blockEditor",
        format!(
            "days {loaded_before}->{loaded_after} y {y_before}->{y_after} height {view_height}/{content_height} focus={}",
            driver::focus_name()
        ),
    );
    shot("03-navigation-journal");

    // A board link opens its canvas directly, with no view switch, and is one history step.
    driver::call_journal(&QString::from("open_page"), &QString::from("Nav A"));
    wait_page("Nav A");
    driver::settle();
    // Scenario: whiteboard-canvas / A board is its own page / A page stays a page
    check(
        "a page opens in its outline with no view switch",
        view() == "page"
            && page() == "Nav A"
            && !driver::visible(&QString::from("outlineButton"))
            && !driver::visible(&QString::from("boardButton"))
            && !driver::visible(&QString::from("boardBlockButton")),
        format!(
            "view={} page={} outline={} board={} add={}",
            view(),
            page(),
            driver::visible(&QString::from("outlineButton")),
            driver::visible(&QString::from("boardButton")),
            driver::visible(&QString::from("boardBlockButton"))
        ),
    );
    driver::click_link(3);
    wait_view("board");
    wait_page("Board Trip");
    driver::settle();
    driver::wait_ms(300);
    // Scenario: whiteboard-canvas / A board opens on its canvas / No view switch
    // Scenario: link-authoring / A link to a board opens its canvas / A link to a board
    check(
        "a board link opens its canvas with no view switch and adds no block",
        view() == "board"
            && page() == "Board Trip"
            && page_blocks(&root, "Board Trip").is_empty()
            && !driver::visible(&QString::from("outlineButton"))
            && !driver::visible(&QString::from("boardButton"))
            && driver::visible(&QString::from("boardBlockButton")),
        format!(
            "view={} page={} blocks={:?} outline={} board={} add={}",
            view(),
            page(),
            page_blocks(&root, "Board Trip"),
            driver::visible(&QString::from("outlineButton")),
            driver::visible(&QString::from("boardButton")),
            driver::visible(&QString::from("boardBlockButton"))
        ),
    );
    back();
    wait_page("Nav A");
    wait_view("page");
    driver::settle();
    // Scenario: navigation-history / Layers over the view are not history steps / A board link is one history step
    check(
        "a board is its own destination, so Back leaves the board",
        page() == "Nav A" && view() == "page",
        format!("view={} page={}", view(), page()),
    );
    forward();
    wait_view("board");
    wait_page("Board Trip");
    driver::settle();
    driver::wait_ms(300);

    // A board card's click is the WebChannel path; it leaves the board for the card's block.
    driver::run_web(&QString::from(format!(
        "window.lognotesAddBlock({canvas_block})"
    )));
    wait_until(|| {
        board_document(&root, "Board Trip").contains(&format!("lognotes://block/{canvas_block}"))
    });
    wait_until(|| {
        driver::journal_property(&QString::from("board_blocks"))
            .to_string()
            .contains(&canvas_block.to_string())
    });
    driver::wait_ms(700);
    driver::run_web(&QString::from(
        "document.querySelectorAll('.ln-card')[0]?.click()",
    ));
    wait_view("page");
    wait_page("Card Source");
    driver::settle();
    // Scenario: navigation-history / A board card opens its block as a history step / From a card back to the board
    check(
        "a board card opens its block with the caret in it",
        view() == "page"
            && page() == "Card Source"
            && driver::focus_name().to_string() == "blockEditor"
            && driver::editor_text(0).to_string() == "canvas target",
        format!(
            "view={} page={} focus={} editor={:?}",
            view(),
            page(),
            driver::focus_name(),
            driver::editor_text(0).to_string()
        ),
    );
    back();
    wait_view("board");
    wait_page("Board Trip");
    driver::settle();
    check(
        "Back from the card returns to the same board",
        view() == "board" && page() == "Board Trip",
        format!("view={} page={}", view(), page()),
    );

    // A canvas change: leave the board with the card on it, come back, and go forward again.
    driver::click_named(&QString::from("journalButton"), 0);
    wait_view("journal");
    driver::settle();
    back();
    wait_view("board");
    wait_page("Board Trip");
    driver::settle();
    driver::wait_ms(300);
    // Scenario: navigation-history / Leaving a destination writes before the view changes / A canvas change survives Back then Forward
    check(
        "a canvas change survives Back then Forward",
        board_document(&root, "Board Trip").contains(&format!("lognotes://block/{canvas_block}"))
            && board_value()["elements"]
                .as_array()
                .is_some_and(|elements| {
                    elements
                        .iter()
                        .any(|element| element["type"].as_str() == Some("embeddable"))
                }),
        format!(
            "view={} document={}",
            view(),
            board_document(&root, "Board Trip")
        ),
    );
    forward();
    wait_view("journal");
    driver::settle();

    // A remembered block that no longer exists falls back inside the same page.
    driver::call_journal(&QString::from("open_page"), &QString::from("Doomed"));
    wait_page("Doomed");
    driver::settle();
    driver::click_block(1);
    wait_until(|| driver::focus_name().to_string() == "blockEditor");
    driver::click_named(&QString::from("journalButton"), 0);
    wait_view("journal");
    driver::settle();
    {
        let mut store = Store::open(database.clone()).expect("open the navigation store");
        store
            .delete_block(doomed_target)
            .expect("delete the remembered block");
    }
    back();
    wait_page("Doomed");
    driver::settle();
    // Scenario: navigation-history / Returning restores the caret or falls back / A deleted block lands on the first editable block
    check(
        "a deleted remembered block lands on the first editable block",
        view() == "page"
            && page() == "Doomed"
            && driver::focus_name().to_string() == "blockEditor"
            && driver::editor_text(0).to_string() == "doomed first",
        format!(
            "view={} page={} focus={} editor={:?}",
            view(),
            page(),
            driver::focus_name(),
            driver::editor_text(0).to_string()
        ),
    );

    // A remembered block hidden by a folded parent falls back the same way.
    driver::call_journal(&QString::from("open_page"), &QString::from("Fold Parent"));
    wait_page("Fold Parent");
    driver::settle();
    driver::click_block(1);
    wait_until(|| driver::focus_name().to_string() == "blockEditor");
    driver::click_named(&QString::from("journalButton"), 0);
    wait_view("journal");
    driver::settle();
    {
        let mut store = Store::open(database.clone()).expect("open the navigation store");
        store
            .set_collapsed(fold_parent, true)
            .expect("fold the remembered block's parent");
    }
    back();
    wait_page("Fold Parent");
    driver::settle();
    // Scenario: navigation-history / Returning restores the caret or falls back / A folded block lands on the first editable block
    check(
        "a folded remembered block lands on the first editable block",
        view() == "page"
            && page() == "Fold Parent"
            && driver::focus_name().to_string() == "blockEditor"
            && driver::editor_text(0).to_string() == "fold parent",
        format!(
            "view={} page={} focus={} editor={:?}",
            view(),
            page(),
            driver::focus_name(),
            driver::editor_text(0).to_string()
        ),
    );

    // Settings and the help are layers, and both stand the keys down.
    let before_settings_view = view();
    let before_settings_page = page();
    driver::click_named(&QString::from("settingsButton"), 0);
    wait_until(|| driver::named_bool(&QString::from("mainWindow"), &QString::from("settingsOpen")));
    back();
    driver::wait_ms(150);
    // Scenario: keyboard-shortcuts / History shortcuts stand down behind overlays / Settings stands the keys down
    check(
        "Settings stands Alt+Left down",
        view() == before_settings_view
            && page() == before_settings_page
            && driver::named_bool(&QString::from("mainWindow"), &QString::from("settingsOpen")),
        format!("view={} page={}", view(), page()),
    );
    driver::close_settings();
    driver::wait_ms(250);

    let before_help_view = view();
    let before_help_page = page();
    driver::press_key(key::SLASH, modifier::CTRL);
    wait_until(|| driver::visible(&QString::from("shortcutsContent")));
    let alt_left = driver::named_text(&QString::from("shortcutsKey"), 4).to_string();
    let alt_right = driver::named_text(&QString::from("shortcutsKey"), 5).to_string();
    back();
    driver::wait_ms(150);
    // Scenario: keyboard-shortcuts / History shortcuts stand down behind overlays / A modal or the help stands the keys down
    check(
        "the help stands Alt+Left down and lists both keys in Global",
        view() == before_help_view
            && page() == before_help_page
            && driver::visible(&QString::from("shortcutsContent"))
            && alt_left == "Alt+Left"
            && alt_right == "Alt+Right",
        format!(
            "view={} page={} help={} keys={alt_left:?}/{alt_right:?}",
            view(),
            page(),
            driver::visible(&QString::from("shortcutsContent"))
        ),
    );
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(300);
    back();
    wait_view("journal");
    driver::settle();

    // Full search results are a destination with their query and no caret.
    driver::press_key(key::K, modifier::CTRL);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    driver::type_text(&QString::from("alpha"));
    wait_until(|| driver::visible(&QString::from("searchList")));
    let before_search_page = page();
    driver::press_key(key::RETURN, modifier::CTRL);
    wait_view("search");
    driver::settle();
    let query = driver::journal_property(&QString::from("view_query")).to_string();
    back();
    wait_view("page");
    driver::settle();
    let returned_page = page();
    forward();
    wait_view("search");
    driver::settle();
    // Scenario: navigation-history / Returning restores the caret or falls back / Search results round trip
    check(
        "search results round trip with the query restored",
        returned_page == before_search_page
            && query == "alpha"
            && driver::journal_property(&QString::from("view_query")).to_string() == "alpha"
            && driver::focus_name().to_string() != "blockEditor"
            && !driver::visible(&QString::from("blockEditor")),
        format!(
            "view={} pages={:?}/{:?} query={:?} restored={:?} focus={} editor_visible={}",
            view(),
            returned_page,
            before_search_page,
            query,
            driver::journal_property(&QString::from("view_query")).to_string(),
            driver::focus_name(),
            driver::visible(&QString::from("blockEditor"))
        ),
    );
    // Esc in full results is a destination change too, so it can be undone.
    driver::press_key(key::ESCAPE, modifier::NONE);
    wait_view("journal");
    driver::settle();
    back();
    wait_view("search");
    driver::settle();
    check(
        "Esc from search results records a step Back can return to",
        view() == "search"
            && driver::journal_property(&QString::from("view_query")).to_string() == "alpha",
        format!(
            "view={} query={:?}",
            view(),
            driver::journal_property(&QString::from("view_query")).to_string()
        ),
    );
    shot("04-navigation-search");

    // A page deleted through its own menu is gone from the world; Back must not reopen or recreate it.
    driver::click_named(&QString::from("journalButton"), 0);
    wait_view("journal");
    driver::settle();
    driver::press_key(key::K, modifier::CTRL);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    driver::type_text(&QString::from("History Dead"));
    wait_until(|| driver::visible(&QString::from("searchList")));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_page("History Dead");
    driver::settle();
    driver::click_named(&QString::from("pageMenuButton"), 0);
    driver::settle();
    driver::click_named(&QString::from("deletePageMenuItem"), 0);
    driver::settle();
    driver::click_named(&QString::from("confirmDeletePage"), 0);
    wait_until(|| {
        driver::journal_property(&QString::from("note"))
            .to_string()
            .starts_with("Deleted")
    });
    driver::settle();
    back();
    driver::wait_ms(400);
    driver::settle();
    let after_history_delete = Store::open(database.clone()).expect("open the navigation store");
    let sidebar_after_delete = driver::journal_property(&QString::from("sidebar")).to_string();
    // Scenario: navigation-history / Back skips a destination that no longer exists / Back skips a deleted page
    check(
        "Back after deleting a page does not reopen or recreate it",
        page() != "History Dead"
            && after_history_delete
                .page_by_name("History Dead")
                .expect("a lookup")
                .is_none()
            && !sidebar_after_delete.contains("History Dead"),
        format!(
            "view={} page={} exists={} sidebar={sidebar_after_delete}",
            view(),
            page(),
            after_history_delete
                .page_by_name("History Dead")
                .expect("a lookup")
                .is_some()
        ),
    );

    // A dead page entry buried under a live one is skipped in the same direction, using only what a
    // user can do: open X, open Y, open X again, delete X from its header, then Back twice.
    driver::click_named(&QString::from("journalButton"), 0);
    wait_view("journal");
    driver::settle();
    for name in ["Skip X", "Skip Y", "Skip X"] {
        driver::press_key(key::K, modifier::CTRL);
        wait_until(|| driver::focus_name().to_string() == "searchField");
        driver::type_text(&QString::from(name));
        wait_until(|| driver::visible(&QString::from("searchList")));
        driver::press_key(key::RETURN, modifier::NONE);
        wait_page(name);
        driver::settle();
    }
    driver::click_named(&QString::from("pageMenuButton"), 0);
    driver::settle();
    driver::click_named(&QString::from("deletePageMenuItem"), 0);
    driver::settle();
    driver::click_named(&QString::from("confirmDeletePage"), 0);
    wait_until(|| {
        driver::journal_property(&QString::from("note"))
            .to_string()
            .starts_with("Deleted")
    });
    driver::settle();
    back();
    wait_page("Skip Y");
    driver::settle();
    check(
        "the first Back after deleting X lands on Y",
        view() == "page" && page() == "Skip Y",
        format!("view={} page={}", view(), page()),
    );
    back();
    wait_view("journal");
    driver::settle();
    let sidebar_after_skip = driver::journal_property(&QString::from("sidebar")).to_string();
    // Scenario: navigation-history / Back skips a destination that no longer exists / Back skips a deleted page
    check(
        "the second Back skips the dead X entry and does not resurrect it",
        view() == "journal"
            && !sidebar_after_skip.contains("Skip X")
            && Store::open(database.clone())
                .expect("open the navigation store")
                .page_by_name("Skip X")
                .expect("a lookup")
                .is_none(),
        format!(
            "view={} page={} sidebar={sidebar_after_skip}",
            view(),
            page()
        ),
    );

    // A restored page does not become a recent visit; opening it through Ctrl+K does.
    driver::press_key(key::K, modifier::CTRL);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    driver::type_text(&QString::from("Visit A"));
    wait_until(|| driver::visible(&QString::from("searchList")));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_page("Visit A");
    driver::settle();
    driver::press_key(key::K, modifier::CTRL);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    driver::type_text(&QString::from("Visit B"));
    wait_until(|| driver::visible(&QString::from("searchList")));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_page("Visit B");
    driver::settle();
    back();
    wait_page("Visit A");
    driver::settle();
    let restored_first =
        driver::accessible(&QString::from("sidebarRow"), 0, &QString::from("name")).to_string();
    let restored_second =
        driver::accessible(&QString::from("sidebarRow"), 1, &QString::from("name")).to_string();
    // Scenario: navigation-history / Restoring a destination does not record a visit / A restored page keeps Recents order
    check(
        "Back to a page keeps Recent order: B stays before A",
        restored_first == "Visit B" && restored_second == "Visit A",
        format!("recent={restored_first:?}, {restored_second:?}"),
    );
    driver::press_key(key::K, modifier::CTRL);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    driver::type_text(&QString::from("Visit A"));
    wait_until(|| driver::visible(&QString::from("searchList")));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_page("Visit A");
    driver::settle();
    let opened_first =
        driver::accessible(&QString::from("sidebarRow"), 0, &QString::from("name")).to_string();
    let opened_second =
        driver::accessible(&QString::from("sidebarRow"), 1, &QString::from("name")).to_string();
    // Scenario: navigation-history / Restoring a destination does not record a visit / A real open records one
    check(
        "opening a page from Ctrl+K makes it the newest recent",
        opened_first == "Visit A" && opened_second == "Visit B",
        format!("recent={opened_first:?}, {opened_second:?}"),
    );

    check_qml_diagnostics(&mut check);
    println!(
        "{}",
        if failures == 0 {
            format!(
                "all navigation steps passed — screenshots in {}",
                shots.display()
            )
        } else {
            format!(
                "{failures} navigation step(s) failed — screenshots in {}",
                shots.display()
            )
        }
    );
    std::process::exit(if failures == 0 { 0 } else { 1 });
}

fn board_document(root: &std::path::Path, name: &str) -> String {
    Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| store.board_by_name(name).ok().flatten())
        .map(|board| board.document)
        .unwrap_or_default()
}
