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

/// How a journal day was worked. There is no value for no saved mode: the absence of a saved mode is
/// that state, so `Option<DayMode>` is saved mode (`None` = no saved mode; the day's effective mode is
/// then office) and the store keeps one nullable column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayMode {
    Remote,
    Office,
}

impl DayMode {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            DayMode::Remote => "remote",
            DayMode::Office => "office",
        }
    }

    pub(crate) fn parse(raw: &str) -> Option<DayMode> {
        match raw {
            "remote" => Some(DayMode::Remote),
            "office" => Some(DayMode::Office),
            _ => None,
        }
    }

    /// The word the view shows for the mode; the same spelling the store and the Markdown carry.
    pub fn label(self) -> &'static str {
        self.as_str()
    }

    /// The effective mode of a saved mode: remote only where remote was saved, office everywhere else.
    pub(crate) fn effective(saved: Option<DayMode>) -> DayMode {
        match saved {
            Some(DayMode::Remote) => DayMode::Remote,
            _ => DayMode::Office,
        }
    }
}

/// A journal day as the column renders it. `page_id` is `None` when the day has never been written to —
/// reading a day must not create it, or scrolling into the past would fill the database with empty pages.
/// `mode` is `None` when the day has no saved mode (effective office); whether the saved mode reads as
/// planned or done is the date's business, not a second field's.
#[derive(Debug, Clone, PartialEq)]
pub struct JournalDay {
    pub journal_date: String,
    pub page_id: Option<i64>,
    pub blocks: Vec<BlockRow>,
    pub mode: Option<DayMode>,
}

/// One calendar quarter's fact: the written days up to today, split by effective mode (a written day
/// with no saved mode counts as office). `percent` is formatted once here so the strip, the statistics
/// page, and the tests all read the same representation, with an empty value when nothing was written.
/// Remote plus office always equals written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteQuarter {
    pub year: i32,
    pub quarter: u8,
    pub remote: usize,
    pub office: usize,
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

/// The current quarter's forecast, over its known days: written days up to today plus future days with a
/// saved mode, each date once. `remote` counts known remote days; `office` counts explicit known office
/// plus written days up to today with no saved mode (effective office), so remote plus office equals
/// `known`. `planned_remote` and `planned_office` count only the future part, explicitly saved.
/// `unmarked_remaining` is calendar days, not a prediction: every day from tomorrow to the quarter's end
/// that has no saved mode yet, with no weekdays or holidays assumed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteForecast {
    pub year: i32,
    pub quarter: u8,
    pub remote: usize,
    pub office: usize,
    pub known: usize,
    pub planned_remote: usize,
    pub planned_office: usize,
    pub unmarked_remaining: usize,
}

impl RemoteForecast {
    pub fn label(&self) -> String {
        format!("Q{} {}", self.quarter, self.year)
    }

    /// The remote share of known days, formatted as the fact's percentage is — or `None` when nothing
    /// is known yet.
    pub fn percent(&self) -> Option<String> {
        (self.known > 0).then(|| format!("{:.2}", self.remote as f64 / self.known as f64 * 100.0))
    }
}

/// How far the quarter calendar may move from today's quarter, either way, in quarters.
pub const REMOTE_CALENDAR_OFFSET_LIMIT: i32 = 200;

/// One natural day of a shown quarter: its saved mode (`None` when none is saved), the effective mode
/// derived from it in core, and whether the day has a block with text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteCalendarDay {
    pub date: String,
    pub saved_mode: Option<DayMode>,
    pub effective_mode: DayMode,
    pub written: bool,
}

/// The shown quarter's counts, split by each date against today: written days up to today by effective
/// mode, future days with a saved mode as planned, and future days with none as unmarked. A written-ahead
/// future day is planned or unmarked, never written, until its date arrives.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteCalendarCounts {
    pub written_remote: usize,
    pub written_office: usize,
    pub planned_remote: usize,
    pub planned_office: usize,
    pub unmarked_future: usize,
}

/// The quarter shown by the remote-work calendar: the quarter `offset` quarters from today's, after
/// clamping, with one entry per natural day of that quarter. `today` echoes the validated date the
/// query was asked as of, so the view paints the echo rather than re-deriving it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteCalendar {
    pub today: String,
    pub year: i32,
    pub quarter: u8,
    pub offset: i32,
    pub counts: RemoteCalendarCounts,
    pub days: Vec<RemoteCalendarDay>,
}

/// One of the coming days, with the saved mode planned for it (or `None` when no mode is saved).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpcomingDay {
    pub date: String,
    pub mode: Option<DayMode>,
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
