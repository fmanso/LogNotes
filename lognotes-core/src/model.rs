//! The rows the store reads and writes.

/// A page is a named node; a journal page is a page pinned to a date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKind {
    Page,
    Journal,
}

impl PageKind {
    pub(crate) fn parse(raw: &str) -> PageKind {
        match raw {
            "journal" => PageKind::Journal,
            _ => PageKind::Page,
        }
    }
}

/// Task markers. Nothing in this build sets one yet; the column exists so the next capability does not
/// need a migration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    Todo,
    Doing,
    Done,
}

impl Marker {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Marker::Todo => "TODO",
            Marker::Doing => "DOING",
            Marker::Done => "DONE",
        }
    }

    pub fn parse(raw: &str) -> Option<Marker> {
        match raw {
            "TODO" => Some(Marker::Todo),
            "DOING" => Some(Marker::Doing),
            "DONE" => Some(Marker::Done),
            _ => None,
        }
    }

    /// The cycle the user gets from Ctrl+Enter and from clicking the box: none → TODO → DOING → DONE →
    /// none. It lives here so the checkbox, the shortcut and the agenda cannot drift apart.
    pub fn next(self) -> Option<Marker> {
        match self {
            Marker::Todo => Some(Marker::Doing),
            Marker::Doing => Some(Marker::Done),
            Marker::Done => None,
        }
    }

    /// The marker a block with none gets on the first press.
    pub fn first() -> Marker {
        Marker::Todo
    }

    pub fn label(self) -> &'static str {
        self.as_str()
    }
}

/// How a block was found to reference a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferenceKind {
    /// An explicit `[[link]]` or `#tag`.
    Linked,
    /// The page's name appearing as plain words.
    Mention,
}

/// One block that references a page, with where it lives.
#[derive(Debug, Clone, PartialEq)]
pub struct ReferenceRow {
    pub block: BlockRow,
    pub page_name: String,
    pub journal_date: Option<String>,
    pub kind: ReferenceKind,
}

/// One row of the agenda: the block that is due, where it lives, and whether its date has passed.
#[derive(Debug, Clone, PartialEq)]
pub struct AgendaRow {
    pub block: BlockRow,
    pub page_name: String,
    pub journal_date: Option<String>,
    pub overdue: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub id: i64,
    pub name: String,
    pub name_key: String,
    pub kind: PageKind,
    pub journal_date: Option<String>,
}

/// What a page rename changed, for the note the user sees.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Renamed {
    pub blocks: usize,
    pub mentions: usize,
}

/// One row of a rendered page: the block plus where it sits in the tree.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockRow {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub depth: u32,
    pub order_key: String,
    pub content: String,
    pub marker: Option<Marker>,
    pub scheduled_date: Option<String>,
    pub collapsed: bool,
    /// How many direct children the block has; a fold control is drawn only when this is nonzero.
    pub child_count: usize,
}

/// One block a search matched, with where it lives and the window of text that matched.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockHit {
    pub block: BlockRow,
    pub page_name: String,
    pub journal_date: Option<String>,
    /// A window of the block's text around the match, as stored — marks and all. The view renders it.
    pub snippet: String,
    /// Where the match sits inside the snippet, in bytes, so the view can highlight what matched.
    pub matched: Option<(usize, usize)>,
}

/// What link and tag completion can offer for a query: the names to show, in rank order, and
/// how many matched in all — so the menu can say there is more instead of going quiet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompletionMatches {
    pub names: Vec<String>,
    pub total: usize,
}

/// What the quick switcher found: pages by name first, then blocks by their text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SearchResults {
    pub pages: Vec<Page>,
    pub blocks: Vec<BlockHit>,
    /// How many matches there are in all, before the caps — what an "all results" count is made of.
    pub total: usize,
}

/// A journal day as the column renders it. `page_id` is `None` when the day has never been written to —
/// reading a day must not create it, or scrolling into the past would fill the database with empty pages.
#[derive(Debug, Clone, PartialEq)]
pub struct JournalDay {
    pub journal_date: String,
    pub page_id: Option<i64>,
    pub blocks: Vec<BlockRow>,
    pub remote: bool,
}

/// One calendar quarter's remote share. `percent` is formatted once here so the strip, the Settings list,
/// and the tests all read the same representation, with an empty value when nothing was written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteQuarter {
    pub year: i32,
    pub quarter: u8,
    pub remote: usize,
    pub written: usize,
}

impl RemoteQuarter {
    pub fn label(&self) -> String {
        format!("Q{} {}", self.quarter, self.year)
    }

    pub fn percent(&self) -> Option<String> {
        (self.written > 0)
            .then(|| format!("{:.2}", self.remote as f64 / self.written as f64 * 100.0))
    }
}

/// One block a proposal wants created, with everything needed to write it as stored.
///
/// The AI adapter produces these; the store refuses any tree it cannot write safely.
#[derive(Debug, Clone, PartialEq)]
pub struct NewBlock {
    pub text: String,
    pub marker: Option<Marker>,
    pub scheduled_date: Option<String>,
    pub children: Vec<NewBlock>,
}

/// The note text size in device-independent pixels, as Settings offers it.
pub const NOTE_SIZE_MIN: u32 = 12;
pub const NOTE_SIZE_MAX: u32 = 24;
pub const NOTE_SIZE_DEFAULT: u32 = 16;

/// The size a stored `note_size` value means: bounded to what Settings offers, and the default when the
/// value is missing or unreadable.
pub fn note_size_from_setting(value: Option<&str>) -> u32 {
    value
        .and_then(|text| text.trim().parse::<u32>().ok())
        .map(|size| size.clamp(NOTE_SIZE_MIN, NOTE_SIZE_MAX))
        .unwrap_or(NOTE_SIZE_DEFAULT)
}

/// A block exactly as stored, used to restore a deleted subtree.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BlockRecord {
    pub id: i64,
    pub page_id: i64,
    pub parent_id: Option<i64>,
    pub order_key: String,
    pub content: String,
    pub marker: Option<Marker>,
    pub scheduled_date: Option<String>,
    pub collapsed: bool,
    pub created_at: String,
    pub updated_at: String,
}
