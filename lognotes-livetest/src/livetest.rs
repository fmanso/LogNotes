//! A scripted run of the real window: press keys, screenshot each step, then check the database.
//!
//! Reached with `cargo run -p lognotes-livetest -- --livetest`. It loads the same
//! `main.qml` the app loads and drives it through the real input path, so what it exercises is what a
//! person gets. Screenshots land in `$TMPDIR/lognotes-livetest/shots/`.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use lognotes_core::{BlockRow, DayMode, Marker, Store};
use serde_json::{Value, json};

use lognotes_qt::MAIN_QML;
use lognotes_qt::driver::{self, key, modifier};

#[path = "livetest_ai.rs"]
mod ai_scenarios;
#[path = "livetest_board_remote.rs"]
mod board_remote;
#[path = "livetest_scenarios.rs"]
mod scenarios;

use ai_scenarios::*;
use board_remote::*;
use scenarios::*;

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
    lognotes_qt::journal::set_database_path(database);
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
    lognotes_qt::journal::set_database_path(database);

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
    let backups = lognotes_qt::backup::directory(&database);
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
        backups.join(lognotes_qt::backup::CHECK_FAILURE_MARKER),
        format!("{failed_name}\n"),
    )
    .expect("the failure marker");
    std::fs::write(
        backups.join(lognotes_qt::backup::FAILED_COPIES_FILE),
        format!("{failed_name}\n"),
    )
    .expect("the failed-copies list");
    lognotes_qt::journal::set_database_path(database);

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
    let _ = std::fs::remove_file(backups.join(lognotes_qt::backup::FAILED_COPIES_FILE));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 400.0);
    driver::settle();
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
    lognotes_qt::journal::set_database_path(database);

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
    lognotes_qt::journal::set_database_path(broken);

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
    lognotes_qt::journal::set_database_path(database.clone());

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

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::type_text(&QString::from(" kept"));
    let typed = driver::editor_text(0).to_string();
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
