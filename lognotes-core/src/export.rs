//! Carrying notes out of the database and back in, as the folder of Markdown Logseq 0.x writes.
//!
//! One file per page in `pages/`, one per day in `journals/`, blocks as nested bullets with their markers
//! and `SCHEDULED` lines. The point is that the notes stay readable without this app — so the writer emits
//! the shape Logseq itself reads, and the reader is tolerant of the shapes a real Logseq folder holds
//! (properties it does not understand, tabs, deeper indentation, deadlines).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::model::{DayMode, Marker, PageKind};
use crate::store::Store;

/// What an export or an import did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Moved {
    pub pages: usize,
    pub days: usize,
    pub blocks: usize,
}

/// How an import treats the graph it is entering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportMode {
    /// Replace the blocks of every page and day the folder names; leave the rest alone. Re-importing the
    /// same folder is idempotent.
    Merge,
    /// Clear every block first, then write the folder. Pages not named by the folder remain, empty.
    ReplaceAll,
}

/// One page or day read from a folder, before anything is written.
pub(crate) struct ParsedPage {
    pub(crate) name: String,
    pub(crate) journal_date: Option<String>,
    pub(crate) bullets: Vec<Bullet>,
    pub(crate) board: bool,
    /// The canvas read from `boards/<name>.excalidraw`, when the folder has one.
    pub(crate) document: Option<String>,
    /// The journal day's saved mode as the file's first line carries it; `None` (no saved mode) when
    /// the file carries no `remote-work::` line.
    pub(crate) mode: Option<DayMode>,
}

/// Write every page and every written day as Markdown under `directory`.
pub fn export_markdown(store: &Store, directory: &Path) -> Result<Moved> {
    let pages_dir = directory.join("pages");
    let journals_dir = directory.join("journals");
    let boards_dir = directory.join("boards");
    for dir in [&pages_dir, &journals_dir, &boards_dir] {
        fs::create_dir_all(dir).map_err(|error| Error::Backup(error.to_string()))?;
    }

    let mut moved = Moved::default();

    for page in store.pages()? {
        if page.kind != PageKind::Page {
            continue;
        }
        let blocks = store.page_blocks(page.id)?;
        let board = store.board_of_page(page.id)?;
        let text = render_page(&blocks, board.is_some(), None, false);
        let path = pages_dir.join(format!("{}.md", file_name(&page.name)));
        fs::write(&path, text).map_err(|error| Error::Backup(error.to_string()))?;
        if let Some(board) = board {
            let path = boards_dir.join(format!("{}.excalidraw", file_name(&page.name)));
            fs::write(&path, board.document).map_err(|error| Error::Backup(error.to_string()))?;
        }
        moved.pages += 1;
        moved.blocks += blocks.len();
    }

    // Every written day, plus every day carrying a mode — a planned day nobody has written yet still
    // exports, as a property-only file, or the plan would not survive the folder. Whether a mode
    // reads as done or planned is decided against the export day, once, here.
    let today = chrono::Local::now()
        .date_naive()
        .format("%Y-%m-%d")
        .to_string();
    let mut pages: BTreeMap<String, i64> = BTreeMap::new();
    for page in store.journal_pages()? {
        if let Some(date) = page.journal_date {
            pages.insert(date, page.id);
        }
    }
    let modes = store.journal_day_modes()?;
    let dates: BTreeSet<String> = pages.keys().chain(modes.keys()).cloned().collect();
    for date in &dates {
        let blocks = match pages.get(date) {
            Some(page_id) => store.page_blocks(*page_id)?,
            None => Vec::new(),
        };
        let mode = modes.get(date).copied();
        let text = render_page(&blocks, false, mode, date.as_str() > today.as_str());
        let path = journals_dir.join(format!("{}.md", date.replace('-', "_")));
        fs::write(&path, text).map_err(|error| Error::Backup(error.to_string()))?;
        moved.days += 1;
        moved.blocks += blocks.len();
    }

    Ok(moved)
}

/// Read a Logseq 0.x folder — `journals/` and `pages/` of nested bullets — into the store.
pub fn import_markdown(store: &mut Store, directory: &Path, mode: ImportMode) -> Result<Moved> {
    let pages = read_folder(directory)?;
    store.import_pages(&pages, mode)
}

/// Parse every file in the folder before anything is written, so an unreadable file cannot leave a
/// half-imported graph.
pub(crate) fn read_folder(directory: &Path) -> Result<Vec<ParsedPage>> {
    let mut pages = Vec::new();

    for file in markdown_files(&directory.join("journals"))? {
        let Some(date) = day_of(&file) else {
            continue;
        };
        let text = read(&file)?;
        pages.push(ParsedPage {
            name: date.clone(),
            journal_date: Some(date),
            bullets: parse(&text),
            board: false,
            document: None,
            mode: leading_day_mode(&text),
        });
    }

    for file in markdown_files(&directory.join("pages"))? {
        let Some(name) = file.file_stem().and_then(|name| name.to_str()) else {
            continue;
        };
        let name = name
            .replace("%2F", "/")
            .replace("%3A", ":")
            .replace("%5C", "\\");
        if name.trim().is_empty() {
            continue;
        }
        let text = read(&file)?;
        let board = has_board_marker(&text);
        let bullets = parse(&text);
        if board && !bullets.is_empty() {
            let relative = folder_relative(directory, &file);
            return Err(Error::BlockOnBoard(format!(
                "the file «{relative}» has bullets; remove them or import it as a plain page"
            )));
        }
        let document = if board {
            let path = directory
                .join("boards")
                .join(format!("{}.excalidraw", file_name(&name)));
            Some(read_document(&path)?)
        } else {
            None
        };
        pages.push(ParsedPage {
            name,
            journal_date: None,
            bullets,
            board,
            document,
            mode: None,
        });
    }

    Ok(pages)
}

/// A board's canvas file. A marked page without one opens empty; an unreadable or invalid file stops
/// the import before anything is written.
fn read_document(path: &Path) -> Result<String> {
    if !path.exists() {
        return Ok(crate::board::EMPTY_DOCUMENT.to_string());
    }
    let text = read(path)?;
    let parsed: serde_json::Value = serde_json::from_str(&text)
        .map_err(|_| Error::Backup(format!("{}: not valid Excalidraw JSON", path.display())))?;
    if !parsed.is_object() {
        return Err(Error::Backup(format!(
            "{}: not valid Excalidraw JSON",
            path.display()
        )));
    }
    Ok(text)
}

fn read(file: &Path) -> Result<String> {
    fs::read_to_string(file).map_err(|error| Error::Backup(format!("{}: {error}", file.display())))
}

/// A path relative to the imported folder, joined with `/` on every platform so one folder reads the
/// same on Windows, macOS and Linux.
fn folder_relative(directory: &Path, file: &Path) -> String {
    let parts: Vec<String> = file
        .strip_prefix(directory)
        .unwrap_or(file)
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.join("/")
}

/// The `.md` files in a folder, sorted so a run is repeatable.
fn markdown_files(directory: &Path) -> Result<Vec<PathBuf>> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Ok(Vec::new());
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
        .collect();
    files.sort();
    Ok(files)
}

/// `journals/2026_11_02.md` — and Logseq's other spellings of the same day.
fn day_of(file: &Path) -> Option<String> {
    let stem = file.file_stem()?.to_str()?;
    let normalised = stem.replace('_', "-").replace('.', "-");
    let date = chrono::NaiveDate::parse_from_str(&normalised, "%Y-%m-%d").ok()?;
    Some(date.format("%Y-%m-%d").to_string())
}

/// The one `remote-work::` value a mode exports as. Done remote keeps the legacy `true` an older
/// build wrote, so a folder from either build reads the same; the other three values name the mode the
/// way the strip does, with `planned` for a day still in the future.
fn remote_work_value(mode: Option<DayMode>, planned: bool) -> Option<&'static str> {
    match (mode, planned) {
        (Some(DayMode::Remote), true) => Some("remote planned"),
        (Some(DayMode::Remote), false) => Some("true"),
        (Some(DayMode::Office), true) => Some("office planned"),
        (Some(DayMode::Office), false) => Some("office"),
        (None, _) => None,
    }
}

/// One page as Markdown: a bullet per block, two spaces per level. A board page carries a marker the
/// Logseq reader ignores, so a LogNotes import can tell the page is a canvas. A marked journal day
/// carries its mode the same way, before its bullets.
fn render_page(
    blocks: &[crate::BlockRow],
    board: bool,
    mode: Option<DayMode>,
    planned: bool,
) -> String {
    let mut out = String::new();
    if board {
        out.push_str("whiteboard:: true\n\n");
    }
    if let Some(value) = remote_work_value(mode, planned) {
        out.push_str("remote-work:: ");
        out.push_str(value);
        out.push_str("\n\n");
    }
    for block in blocks {
        let indent = "  ".repeat(block.depth as usize);
        let marker = block.marker.map(Marker::label).unwrap_or("");
        let mut lines = block.content.split('\n');

        let first = lines.next().unwrap_or("");
        out.push_str(&indent);
        out.push_str("- ");
        if !marker.is_empty() {
            out.push_str(marker);
            out.push(' ');
        }
        out.push_str(first);
        out.push('\n');

        // What follows the first line stays inside the block, indented under the bullet.
        for line in lines {
            out.push_str(&indent);
            out.push_str("  ");
            out.push_str(line);
            out.push('\n');
        }

        if let Some(date) = block.scheduled_date.as_deref() {
            out.push_str(&indent);
            out.push_str("  SCHEDULED: <");
            out.push_str(date);
            out.push_str(">\n");
        }
    }
    out
}

/// One bullet per block, with its children nested under it.
pub(crate) struct Bullet {
    pub(crate) depth: usize,
    pub(crate) marker: Option<Marker>,
    pub(crate) scheduled: Option<String>,
    pub(crate) content: String,
}

/// The bullets in a Markdown page, tolerantly: tabs or spaces, any indent step, properties it does not
/// know, and continuation lines that belong to the bullet above them.
fn parse(text: &str) -> Vec<Bullet> {
    let mut bullets: Vec<Bullet> = Vec::new();
    let mut current: Option<usize> = None;

    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            continue;
        }

        let indent = line.len() - trimmed.len();
        let indent = line[..indent].chars().fold(0, |width, character| {
            width + if character == '\t' { 2 } else { 1 }
        });

        // A bullet starts a block; everything else either belongs to it or is a property of it.
        let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        else {
            let Some(index) = current else {
                continue;
            };
            if let Some(date) = scheduled_in(trimmed) {
                bullets[index].scheduled = Some(date);
                if bullets[index].marker.is_none() {
                    bullets[index].marker = Some(Marker::Todo);
                }
            } else if !is_property(trimmed) {
                // A continuation line: part of the block above. Only the bullet's own indent is
                // removed — what is left is the line's own indentation, which is what keeps a code
                // sample inside a block readable.
                let own = bullets[index].depth * 2 + 2;
                let keep: String = line.chars().skip(own).collect();
                if !bullets[index].content.is_empty() {
                    bullets[index].content.push('\n');
                }
                bullets[index].content.push_str(keep.trim_end());
            }
            continue;
        };

        let (inline_scheduled, rest) = match leading_scheduled(rest) {
            Some((date, rest)) => (Some(date), rest),
            None => (None, rest),
        };
        let (mut marker, rest) = split_marker(rest);
        let (after_scheduled, rest) = match leading_scheduled(rest) {
            Some((date, rest)) => (Some(date), rest),
            None => (None, rest),
        };
        if let Some(date) = inline_scheduled.or(after_scheduled) {
            if marker.is_none() {
                marker = Some(Marker::Todo);
            }
            bullets.push(Bullet {
                depth: indent / 2,
                marker,
                scheduled: Some(date),
                content: rest.to_string(),
            });
        } else {
            bullets.push(Bullet {
                depth: indent / 2,
                marker,
                scheduled: None,
                content: rest.to_string(),
            });
        }
        current = Some(bullets.len() - 1);
    }

    bullets
}

/// A Logseq task marker at the start of a bullet, mapped onto the two task states this app keeps.
fn split_marker(text: &str) -> (Option<Marker>, &str) {
    let (word, rest) = text.split_once(' ').unwrap_or((text, ""));
    let marker = match word {
        "TODO" | "LATER" | "WAITING" | "DOING" | "NOW" => Some(Marker::Todo),
        "DONE" | "CANCELED" | "CANCELLED" => Some(Marker::Done),
        _ => None,
    };
    if marker.is_some() {
        (marker, rest)
    } else {
        (None, text)
    }
}

/// `SCHEDULED: <2026-11-05>` (or without angle brackets) at the start of a line, and what follows it.
fn leading_scheduled(line: &str) -> Option<(String, &str)> {
    let rest = line
        .strip_prefix("SCHEDULED:")
        .or_else(|| line.strip_prefix("scheduled:"))?
        .trim_start();
    let (date_text, tail) = if let Some(after) = rest.strip_prefix('<') {
        let (date, tail) = after.split_once('>')?;
        (date, tail)
    } else {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        (&rest[..end], &rest[end..])
    };
    let parsed = chrono::NaiveDate::parse_from_str(date_text.trim(), "%Y-%m-%d").ok()?;
    Some((parsed.format("%Y-%m-%d").to_string(), tail.trim_start()))
}

/// `SCHEDULED: <2026-11-05>` in any of the spellings Logseq writes.
fn scheduled_in(line: &str) -> Option<String> {
    leading_scheduled(line).map(|(date, _)| date)
}

/// The marker that tells a LogNotes import a page is a board. The block parser drops it as a property,
/// so `read_folder` looks for it in the raw file before parsing.
fn has_board_marker(text: &str) -> bool {
    text.lines().any(|line| line.trim() == "whiteboard:: true")
}

/// The mode a journal file's first line carries. The reader is tolerant where the writer is exact:
/// `true` (the legacy spelling) and `remote` both mean remote, and a trailing ` planned` — the writer's
/// mark of a future day — is read and dropped, because the file's own date already says whether the
/// day is planned or done. Anything else, including no line at all, is no saved mode.
fn leading_day_mode(text: &str) -> Option<DayMode> {
    let line = text.lines().next()?.trim();
    let value = line.strip_prefix("remote-work::")?.trim().to_lowercase();
    let value = value.strip_suffix(" planned").unwrap_or(&value);
    match value {
        "true" | "remote" => Some(DayMode::Remote),
        "office" => Some(DayMode::Office),
        _ => None,
    }
}

/// A block property this app does not keep: Logseq's `key:: value`, and its date properties, which use
/// a single colon.
fn is_property(line: &str) -> bool {
    if line.starts_with("DEADLINE:") || line.starts_with("deadline:") {
        return true;
    }
    let Some((key, _)) = line.split_once("::") else {
        return false;
    };
    !key.is_empty()
        && key
            .chars()
            .all(|character| character.is_alphanumeric() || character == '-' || character == '_')
}

/// A page name as a file name: the characters a filesystem refuses are escaped the way Logseq escapes them.
fn file_name(name: &str) -> String {
    name.replace('/', "%2F")
        .replace(':', "%3A")
        .replace('\\', "%5C")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_written_as_nested_bullets_with_markers_and_schedules() {
        let blocks = vec![
            crate::BlockRow {
                id: 1,
                parent_id: None,
                depth: 0,
                order_key: String::new(),
                content: "pay the bill".to_string(),
                marker: Some(Marker::Todo),
                scheduled_date: Some("2026-11-05".to_string()),
                collapsed: false,
                child_count: 0,
            },
            crate::BlockRow {
                id: 2,
                parent_id: Some(1),
                depth: 1,
                order_key: String::new(),
                content: "for the studio".to_string(),
                marker: None,
                scheduled_date: None,
                collapsed: false,
                child_count: 0,
            },
        ];

        let text = render_page(&blocks, false, None, false);

        assert_eq!(
            text,
            "- TODO pay the bill\n  SCHEDULED: <2026-11-05>\n  - for the studio\n"
        );
    }

    #[test]
    fn a_multi_line_block_stays_one_block() {
        let blocks = vec![crate::BlockRow {
            id: 1,
            parent_id: None,
            depth: 0,
            order_key: String::new(),
            content: "```python\ndef f():\n    return 1\n```".to_string(),
            marker: None,
            scheduled_date: None,
            collapsed: false,
            child_count: 0,
        }];

        let text = render_page(&blocks, false, None, false);
        let read_back = parse(&text);

        assert_eq!(read_back.len(), 1, "one bullet, not four");
        assert_eq!(
            read_back[0].content,
            "```python\ndef f():\n    return 1\n```"
        );
    }

    // Scenario: markdown-portability / Import reads a Logseq 0.x folder tolerantly / A real Logseq page
    #[test]
    fn properties_and_deadlines_are_tolerated() {
        let text = "\
- a note\n  id:: 65f0\n  collapsed:: true\n  DEADLINE: <2026-11-09>\n- LATER another\n";
        let bullets = parse(text);

        assert_eq!(bullets.len(), 2);
        assert_eq!(bullets[0].content, "a note", "properties are not content");
        assert_eq!(bullets[1].marker, Some(Marker::Todo), "LATER is a todo");
    }

    #[test]
    fn tabs_and_deeper_indentation_still_nest() {
        let text = "- one\n\t- two\n    - three\n";
        let bullets = parse(text);

        assert_eq!(
            bullets.iter().map(|b| b.depth).collect::<Vec<_>>(),
            [0, 1, 2]
        );
    }

    // Scenario: markdown-portability / Import reads a Logseq 0.x folder tolerantly / A date file name
    #[test]
    fn a_journal_file_names_its_day() {
        assert_eq!(
            day_of(Path::new("journals/2026_11_02.md")).as_deref(),
            Some("2026-11-02")
        );
        assert_eq!(
            day_of(Path::new("journals/2026-11-02.md")).as_deref(),
            Some("2026-11-02")
        );
        assert_eq!(day_of(Path::new("journals/notes.md")), None);
    }
}
