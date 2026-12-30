---
id: lognotes-core
type: module-design
status: active
title: lognotes-core — model, store, and queries
parent: architecture
tags: [rust, sqlite, storage]
---

# lognotes-core

Owns the note model and everything derived from it — pages, blocks, sibling order, link extraction, the
agenda rule — behind one small command-and-query surface. It is the only crate that speaks SQL.

## Responsibility

Turn commands into durable state and answer queries from it. It knows nothing about widgets, threads it
did not create, or how a block is drawn. What it guarantees is that the database can never be left in a
state the invariants in `architecture` forbid.

It also reads block text: one markdown scanner answers what a block links to, how it should look, and
which fences a diagram comes from, so the link table and the rendering cannot disagree.

## Boundary

- **Allowed dependencies:** `rusqlite` (with bundled SQLite), the standard library, and small utility
  crates for dates and ordering keys. Nothing from the workspace — this crate is a leaf.
- **Forbidden:** Qt or cxx-qt types, any dependency on `lognotes-qt`, async runtimes, network clients,
  global mutable state.
- **Depended on by:** `lognotes-qt`, which calls in and never the reverse. Keeping the arrow one-way is
  what lets the model be tested with `cargo test` alone.

`Store` is single-threaded by contract: created, used, and dropped on one thread, and not `Sync`. The
bridge owns the worker thread and is responsible for that guarantee.

## Schema

```sql
CREATE TABLE page (
  id           INTEGER PRIMARY KEY,
  name         TEXT NOT NULL,               -- as the user typed it
  name_key     TEXT NOT NULL UNIQUE,        -- lowercased + trimmed; identity for links
  kind         TEXT NOT NULL CHECK (kind IN ('page', 'journal')),
  journal_date TEXT,                        -- 'YYYY-MM-DD' for journals, NULL for pages
  created_at   TEXT NOT NULL,
  updated_at   TEXT NOT NULL,
  CHECK ((kind = 'journal') = (journal_date IS NOT NULL))
);
CREATE UNIQUE INDEX page_journal_date ON page(journal_date) WHERE journal_date IS NOT NULL;

CREATE TABLE journal_day (
  date TEXT PRIMARY KEY,                    -- 'YYYY-MM-DD'; a day may be marked before it is written
  mode TEXT CHECK (mode IN ('remote', 'office'))  -- NULL = no saved mode (effective office); no other column
);

CREATE TABLE block (
  id             INTEGER PRIMARY KEY,
  page_id        INTEGER NOT NULL REFERENCES page(id) ON DELETE CASCADE,
  parent_id      INTEGER REFERENCES block(id) ON DELETE CASCADE,  -- NULL = top level of the page
  order_key      TEXT NOT NULL,             -- fractional key, unique among siblings
  content        TEXT NOT NULL DEFAULT '',
  search_text    TEXT NOT NULL DEFAULT '',  -- derived: content with image references replaced by alt text
  marker         TEXT CHECK (marker IN ('TODO', 'DONE')),  -- NULL = plain block
  scheduled_date TEXT,                      -- 'YYYY-MM-DD' or NULL
  collapsed      INTEGER NOT NULL DEFAULT 0,
  created_at     TEXT NOT NULL,
  updated_at     TEXT NOT NULL
);
CREATE UNIQUE INDEX block_sibling_order ON block (page_id, IFNULL(parent_id, 0), order_key);
CREATE INDEX block_page  ON block (page_id);
CREATE INDEX block_agenda ON block (scheduled_date)
  WHERE scheduled_date IS NOT NULL AND marker IS NOT NULL;

CREATE TABLE block_link (
  block_id INTEGER NOT NULL REFERENCES block(id) ON DELETE CASCADE,
  page_id  INTEGER NOT NULL REFERENCES page(id) ON DELETE CASCADE,
  kind     TEXT NOT NULL CHECK (kind IN ('link', 'tag')),
  PRIMARY KEY (block_id, page_id)
);
CREATE INDEX block_link_page ON block_link (page_id);

CREATE TABLE asset (
  hash       TEXT PRIMARY KEY,              -- SHA-256 of the bytes, lowercase hex
  mime       TEXT NOT NULL CHECK (mime IN ('image/png', 'image/jpeg', 'image/webp', 'image/gif')),
  width      INTEGER NOT NULL,
  height     INTEGER NOT NULL,
  bytes      BLOB NOT NULL,
  created_at TEXT NOT NULL
);

CREATE TABLE block_asset (
  block_id INTEGER NOT NULL REFERENCES block (id) ON DELETE CASCADE,
  hash     TEXT NOT NULL REFERENCES asset (hash),
  PRIMARY KEY (block_id, hash)
);
CREATE INDEX block_asset_hash ON block_asset (hash);

CREATE VIRTUAL TABLE block_fts USING fts5 (search_text, content = 'block', content_rowid = 'id');
```

**v3** adds `page.favourite`, `page.visit_order` and a `setting` table. A page can be starred for the
sidebar; it remembers the order it was opened in as a *counter*, not a clock — two pages opened in the
same millisecond still have a definite order, and a clock that jumps backwards cannot reshuffle the
list; and the app keeps its own settings (the theme, the note font, and the note size) in the same file as the notes, so the notes and the
app's settings share one file. Starring and visiting stay outside the undo history: a star is
not an edit to a note, and neither is opening one.

**v4** added `board`, `node`, and `edge`: a native whiteboard with owned cards, portal cards, shapes, and
edges. It was replaced before release; the tables are dropped by v5.

**v5** gives a board its canvas as one text column, `board.document`, holding the Excalidraw JSON the web
view saves. A card is an `embeddable` element inside that document, named by a block id; the document stores
no block text. The `node` and `edge` tables are dropped in the same step. A version 4 board keeps its page
identity and opens with the empty document. The step is otherwise additive.

**v6** adds `journal_day`, a date-keyed binary `remote` flag. It is a table of its own rather than a `page`
column so a day can be marked before it has notes, and marking it never creates the page row a note would.
A date with no row is not remote; existing days are not remote.

**v7** replaces that flag with the day's one nullable `mode`: `remote` and `office` are the only values, and
NULL — or no row at all — is unclassified, which is not office. The step recreates the table in one
transaction: `remote` 1 becomes `remote`, `remote` 0 becomes NULL, so every marking survives and none is
invented. There is no flag column beside the mode; the nullable column is the whole tri-state. Whether a
mode reads as planned or done is never stored: the date says it (future planned, past or today done).

**v9** stores image bytes in the database, addressed by content: an `asset` row per distinct image
(SHA-256 hash as the key, so the same screenshot pasted twice is one row), a derived `block_asset`
join rebuilt from the block text on every write like `block_link`, and a derived `block.search_text`
projection — the content with every `![alt](asset:<hash>)` reference replaced by its alt text — that
`block_fts` now indexes instead of the raw content, so alt text is searchable and a hash never is. The
step backfills both derived columns through the scanner and rebuilds the index inside its transaction;
the empty projection is indexed first, because an external-content FTS5 `delete` must name a row the
index actually holds. Keeping the bytes in the one file is what keeps backup, restore, and the
pre-migration copy whole. Assets no block references are swept once, on open, before the first
snapshot — never mid-session, so undo can always restore a block with its image.

**v8** removes the in-between task state: a `DOING` row becomes `TODO`, and a row with no marker that
carries a `scheduled_date` becomes `TODO`, so a dated block is always a task. Existing `DONE` rows stay
done and no date is dropped.

Two conventions the schema encodes deliberately:

- **Dates are text in `YYYY-MM-DD`.** Lexicographic order is calendar order, so range predicates stay
  plain string comparisons and no timezone ever enters the store. `scheduled_date` is a property of a
  task; the UI never writes a date without a task state, and the v8 migration and import turn a dated
  marker-less row into an open task. The agenda rule decides what to list.
- **`block_fts` is an external-content FTS5 table over `block.search_text`** (over `block.content`
  before v9), kept current by the three triggers (`insert`/`delete`/`update OF search_text`) plus a
  rebuild in the v9 step. This reverses this
  document's earlier note that the store would maintain it by hand: for external-content FTS5 the special
  `'delete'` command needs the *old* text, which only the trigger has. A v1 database upgrades in place.

## Commands

Every command validates, applies in one transaction, refreshes the derived rows it touches
(`block_link`, `block_asset`, `block_fts`), and returns the snapshot its caller should render. Nothing half-applied is
ever visible.

| Command | Effect |
| --- | --- |
| `create_page(name)` | Creates a page, or returns the existing one whose `name_key` matches. |
| `ensure_page(name)` | Find-or-create a named page — what extraction calls when `[[Name]]` names something new. Empty names are refused with `BadPageName`. |
| `rename_page(page, name)` | Renames a named page and rewrites the `[[links]]` and `#tags` that resolve to it outside code, as one undo step. Refuses dates, journal days, duplicates, and malformed names. Returns how many blocks changed and how many plain mentions were left. |
| `delete_page(page)` | Removes a named page and its blocks as one undo step. Refused for journal days and while any block explicitly links to the page. |
| `journal_page(date)` | **Lookup only**: the journal page for that date, or none. Reading never writes — that is what lets the column scroll past a year of empty days without creating them. |
| `ensure_journal_page(date)` | Finds or creates the journal page for that date. Called only when something is actually written to the day. |
| `is_date_name(name)` | Whether a name is a strict `YYYY-MM-DD` and therefore a journal day. Used by the view to open a day without writing a row. |
| `insert_block(page, after, content)` | New block as the next sibling of `after` (or last child), with a key between its neighbours. A page with a board row is refused with `BlockOnBoard`: a board holds no blocks. |
| `update_content(block, content)` | Re-extracts links and reindexes text. |
| `attach_image(block, caret, bytes, alt)` | Validates the bytes by magic first (PNG, JPEG, WebP, GIF; never SVG, never by extension — an oversized non-image is `UnsupportedImage`, only an oversized real image is `ImageTooBig`), refuses over 20 MiB or 50 megapixels with a named error, reads the pixel size from the header without decoding, stores the bytes under their SHA-256 (deduplicated), and inserts `![alt](asset:<hash>)` at the caret — one transaction, one undo step. The alt is sanitised (`[`, `]`, newlines become spaces). Returns the hash. `attach_images` is the same for several images at once, all validated before anything is written; an empty slice attaches nothing and records no undo step. A refusal changes nothing. |
| `split_block(block, offset)` | One command for Enter mid-block: keeps the text before `offset`, moves the rest into a new sibling. Splitting and inserting separately would show up as two undo steps. |
| `set_marker(block, marker)` | Sets or clears the marker directly. Clearing it (`None`) also clears the scheduled date in the same undo step, so `Remove task` returns the block to plain in one step. |
| `set_marker_with_content(block, marker, text)` | The marker and a rewritten text, as one undo step: what a slash command does when it takes the token it replaced out of the text at the same time. Clearing the marker also clears the scheduled date in that same step. |
| `set_scheduled(block, date)` | Sets or clears the scheduled date. Scheduling a plain block also marks it TODO, in the same composite action, because the agenda lists tasks and a date on an untasked block would silently never appear. Clearing the date leaves the task and its done state unchanged. |
| `set_scheduled_with_content(block, date, text)` | The same date rule with a rewritten text, again as one step. |
| `indent(block)` / `outdent(block)` | Re-parents within the same page, keeping a valid key among the new siblings. |
| `indent_with_content(block, text)` / `outdent_with_content(block, text)` | The same move with a rewritten text, as one undo step: what a slash command does when it takes the token it replaced out of the text at the same time. Where the block has nowhere to move, the text write is the whole step. |
| `delete_block(block)` | Removes the block and its subtree. |
| `set_favourite(page, bool)` | Stars or unstars a page. Outside the undo history. |
| `record_visit(page)` | Records that a page was opened, by bumping a counter. Outside the undo history. |
| `set_collapsed(block, bool)` | Persists fold state. Outside the undo history. |
| `set_day_mode(date, Option<DayMode>)` | Sets a journal day's saved mode, or clears it to no saved mode with `None` (which deletes the row). Validates the date, upserts `journal_day`, and never touches `page`. Outside the undo history, like the star; an import writes modes through the private `Action::SetDayMode` instead, so they undo with the import. |
| `apply_consolidation(request)` | Writes one project digest (brief, timeline, last-consolidated date) and its agent tasks as a single composite action. An empty brief keeps the existing brief byte-identical; only the explicit `clear_brief` flag removes it, keeping marker and timeline. Refuses a journal day or board, a backwards `through`, a mismatched optional `expected_base`, duplicates, invalid dates, self-links, task provenance and oversized payloads before writing. Returns the through date, source days, counts, and block ids. `project_context` narrows human notes, sources/children and human open tasks by the shared source-exclusion predicates; `advance_consolidation` moves only the marker (creating/inserting as needed, refusing duplicates and non-advancing targets) in one undo step. |
| `create_board(name)` | Creates a page and its board with the empty document. The name of an existing board returns that board without a second row; the name of a plain page is refused with `PageExists`; a journal day with `BoardOnJournal`. A page never becomes a board, and a board page cannot hold blocks. Creation is outside undo, like page creation. |
| `board_document(page)` | The stored Excalidraw document. A page without a board is `NotABoard`. |
| `save_board_document(page, document)` | Stores the document after checking it is a JSON object. A plain debounced write, outside app undo; the canvas owns its own history. |
| `board_blocks(ids, ink)` | The canonical projection for the cards: content, rendered HTML, marker, schedule, page name, journal day. A block that no longer exists returns `None`; the caller renders `Missing block`. |
| `undo()` / `redo()` | Apply the recorded inverse (or replay it) and return whether anything happened. |

Page creation is deliberately **outside** the history: undoing the first block of a day leaves an empty
page behind rather than deleting it. A page is an address, and an address that disappears under the
cursor is worse than one that lingers.

Renaming is one action, not a page update plus edits: the page row changes first, then every block whose
markdown scan names the old key is rewritten and reindexed, and the inverse swaps both halves in the same
order. Plain mentions are left as prose and counted in the result. Deleting is refused while `block_link`
still holds a row for the page, because a surviving `[[link]]` would recreate it on the next save; plain
mentions do not block. Journal days are never renamed or deleted.

## Queries

| Query | Returns |
| --- | --- |
| `page_by_name(name_key)` | Page row, or none. |
| `page_blocks(page)` | Flattened rows: `id`, `depth`, `content`, `marker`, `scheduled_date`, `collapsed`, `child_count` — pre-order, honouring the order key. A collapsed block is included with its children omitted. |
| `page_blocks_all(page)` | The same rows, including the descendants a folded block hides. Agent context must see the whole project record, not only what the view is showing. |
| `pages()` | Every page, ordered by `name_key` — the page switcher's list. Written journal days are included, because a date is a name a block can link to; a day nobody wrote has no row, and scrolling the column is what reaches it. |
| `board_names()` | The named pages that have a `board` row, in `name_key` order — the New board dialog's page check and the sidebar/switcher type mark. One query, never a per-page loop. |
| `references(page)` | `ReferenceRow`s: blocks that link this page (`ReferenceKind::Linked`, from `block_link`) followed by plain mentions (`Mention`, from `block_fts`, minus the blocks that already link, matched on whole words). Each row carries the block's own page name and journal date. |
| `day(date)` | `JournalDay`: the day's blocks and its saved `mode` (`None` when no mode is saved; the effective mode is then office), or an empty block list with no page id when the day was never written. |
| `day_mode(date)` | The saved mode a journal day carries. A date with no `journal_day` row, or no saved mode, is `None` (effective office). |
| `remote_quarters(today)` | The fact: one `RemoteQuarter` per calendar quarter with written days up to `today`, newest first — `year`, `quarter`, `remote`, `office`, `written`, `label()`, and a two-decimal `percent()` of remote over written (none when nothing was written; remote plus office always equals `written`, because a written day with no saved mode counts as office). A written day is a journal page with at least one block whose content is not whitespace; a future day written ahead of time is written but planned, so it enters the fact only on its date. |
| `remote_forecast(today)` | The current quarter's forecast over its known days — written days up to `today` plus future days in the quarter carrying a saved mode, each date once however much was written into it ahead: known `remote` count, known `office` count (explicit known office plus written days up to `today` with no saved mode, so `known` equals remote plus office), `planned_remote`/`planned_office` for the future part only (explicitly saved), `known`, a two-decimal `percent()` of remote over known, and `unmarked_remaining` calendar days from tomorrow to the quarter's end with planned days taken out (no weekdays or holidays assumed). |
| `remote_calendar(today, quarter_offset)` | The shown quarter `quarter_offset` quarters from today's, clamped to ±200: a `RemoteCalendar` echoing the validated `today` with `year`, `quarter`, and the effective `offset`; one `RemoteCalendarDay { date, saved_mode, effective_mode, written }` per natural day of the quarter (the enumeration is the dedupe; `effective_mode` comes from the one core helper — saved remote is remote, everything else office); and `RemoteCalendarCounts { written_remote, written_office, planned_remote, planned_office, unmarked_future }` split by date against `today` — written days up to today by effective mode, future days with a saved mode as planned, future days with none as unmarked, so a past quarter has no planned or unmarked days and a future quarter no written days, written-ahead included. An invalid `today` follows the same validated error path as the other remote queries. |
| `pages_by_favourite()` | The starred pages, by name — the sidebar's Favourites. Journal days are never among them. |
| `recent_pages(limit)` | Named pages ordered by `visit_order`, newest first — the sidebar's Recent. Ordering is exact because it is a counter, not a timestamp. |
| `completion_candidates(query, kind, limit)` | `CompletionMatches { names, total }` for the `[[`/`#` menus: exact case-insensitive, then prefix, then substring matches; inside a level, `visit_order` newest first (never opened last, the same counter as `recent_pages`), then name. An empty query is one prefix level, so recency leads. Tag completions only return names `tag_representable` accepts; written journal days are candidates either way. `names` is capped at `limit`; `total` counts every match. |
| `is_favourite(page)` | Whether a page is starred, for the star in its header. |
| `setting(key)` / `set_setting(key, value)` | The app's own settings: `theme`, `font_family`, and `note_size` today. A missing key is `None`, not an error. `note_size` is a whole number of DIP from 12 to 24; a missing or unreadable value means 16, and a value outside the range is clamped when read. |
| `board_of_page(page)` / `board_by_name(name)` | The board row — page id, document, background, timestamps — or none. A page without a board is not a board. |
| `board_blocks(ids, ink)` | One `CardBlock` or `None` per id, in the order asked. |
| `block_images(block)` | The block's `asset:` references in text order, duplicates included: alt, hash, and whether the bytes are stored (with mime and pixel size when they are). A dangling reference reports `stored: false`; the block stays editable. Remote and folder references are not listed — nothing is drawn for them, and their alt shows in the text line instead. |
| `asset(hash)` | One stored image with its bytes, or none — what the bridge materialises for the view. |

## Boards

A board is a named page with one Excalidraw document. A page and a board are separate types: nothing in the
store converts one into the other, and `create_board` is the only command that writes a board row. The store
keeps the JSON text and never parses a shape; the view draws it. A block card is an `embeddable` element
whose `link` is `lognotes://block/<id>` and whose `customData.blockId` is the same id. The element stores no
block text: the app projects the canonical block on every request, so a card cannot drift from its block.

A board page holds no blocks: the private `Action::Insert` refuses one with `BlockOnBoard`, so every command
that would add a block fails visibly. A block that an older graph left behind is still readable and
deletable, and undo restores it through `Action::InsertSubtree`; no delete is turned into a silent no-op.
Search still lists a board as a page but never its blocks: the block query and the total both exclude a
page with a board row, and Ctrl+K and the Block + picker share that query.

The document is written by a debounced `save_board_document`, outside app undo. Excalidraw owns the
canvas's own undo. Deleting a board page captures the document (`BoardCapture`), so one app undo restores
the page and its canvas.

An import writes a board and its document through `Action::SetBoard`, which carries both the before and the
after document, so the whole import is still one undo step and a re-import can replace the canvas.

## Project consolidation

A project is a named page. Journal blocks that explicitly link it — `[[Project Alpha]]` or
`#ProjectAlpha` — are its sources; a plain mention is not a source. The source is the whole root subtree:
if a day says `Worked on [[Project Alpha]]` and the details are children, those children are part of the
source. The ancestor chain is returned as framing. The project page itself is never a source, so its digest
cannot feed on its own output.

The page carries at most one top-level heading:

```text
## Agent digest (auto-generated)
  Last consolidated: [[2026-11-22]]
  ### Current state
  ### Decisions
  ### Open questions
  ### Timeline
```

The heading's descendants are the agent-owned subtree. A consolidation replaces the brief sections, keeps
and extends the timeline, and updates `Last consolidated`; every block outside that subtree is left
byte-for-byte alone. A missing section is created at the top of the page; two are refused. A proposed digest
that links its own page is refused.

Timeline entries are one per journal day. The store formats an entry as
`<date>: <text> [[<date>]]` and merges by date, so a re-run does not add a second entry. A brief item carries
its source days; the store appends the missing `[[date]]` links and marks an item with no sources as
`(unsourced)`.

Agent tasks live in today's journal under at most one top-level root per project:

```text
- [agent] [[Project Alpha]] tasks
    - TODO Review cache invalidation [[2026-11-20]]
```

The root begins with `[agent]` and links the project; the tasks are children marked `TODO`, with no
scheduled date. A task always links its source journal day. Creation reuses the marked root, refuses a
second matching root, and skips an exact normalized duplicate of an existing agent task across earlier days.
Closing changes the marker of a block under an `[agent]` root only; it never rewrites text or touches a
human task. Any journal root beginning with `[agent]` and its descendants are excluded from project
context, so the agent cannot consume its own output. Removing the marker makes the block ordinary journal
content again.

The whole consolidation — digest, timeline, last-consolidated date, task creation, and task closure — is one
composite undo action. Validation happens before the first write: named page only (never a journal day or a
board), ISO through date not in the future, dated timeline entries, sourced tasks, no self-link, one digest
section, and a bounded payload. No schema change backs any of this; the digest and tasks are ordinary blocks.
Remote work is covered in the journal and export suites: effective-office counts per quarter (a written
day with no saved mode counts as office, remote plus office equals written), a future written day
entering the fact on its date, forecast deduplication for a written-ahead day and for today, the forecast
split (written days without a saved mode are effective office in the known office count, while a future
day without a saved mode is unmarked and adds to neither `known` nor `planned_office`), calendar-day
remaining unmarked counts, the quarter calendar's echo, whole-quarter enumeration and counts by date
against its echoed today, and the Markdown round trip for
done remote, done office, planned modes (written and unwritten), and the legacy `true`.

## Derived link state

Extraction runs inside every write that touches block text (`insert_block`, `update_content`, `split_block`,
and the restore path of a delete's inverse), in the same transaction, so `block_link` can never lag the text
it came from. `[[Page Name]]` and `#tag` are recognised; spans inside inline code are skipped; aliases and
`#[[multi word tags]]` are not supported.

Two consequences worth stating: extraction *creates* the pages it names (a link is an assertion the page
exists), while a plain mention matches only pages that already exist — prose never conjures a page. Pages
created by extraction stay behind if the link is later removed, like journal pages created by typing.

A name that is a strict `YYYY-MM-DD` date is not a page name but a journal day: extraction finds or creates
that day's row instead (`ensure_page_on`), and the same lookup is what `open_page`, the placeholder's
materialise path and the switcher use. A name that only *looks* like a date — `2026-4-3`, `2026-04-31` —
stays an ordinary page, because `ensure_date` round-trips the string before accepting it.

## Ordering keys

Sibling order is a fractional key: a sortable string strictly between two neighbours, no renumbering on
insert. Keys are generated in exactly one place in this crate, and the unique sibling index is the
backstop against a duplicate. Repeated insertion into the same gap lengthens keys; at personal-note scale
that is invisible, and a rebalance is therefore not implemented.

## Code fences

`code` reads a fence's language and lexes its body into `Keyword`, `String`, `Comment` and `Number` runs.
Six families — shell, PowerShell, Python, C-like, markup and SQL — share one scanner and differ in little
more than their comment markers, quote characters and keyword lists. It is a lexer, not a parser: it never
fails, and an unterminated string stops at the end of its line, so one stray quote cannot paint the rest of a
fence. A fence naming an unknown language yields no tokens, which renders as plain code.

`to_html_block` takes the four colours as `CodeColours` instead of owning them: colour is the view's
decision, and Qt's rich text accepts colours inline only, so passing them in is what keeps the palette in one
place without a second HTML renderer.

## Link extraction

On every content write, the store extracts:

- `[[Page Name]]` — any text except brackets; creates the page if missing (`kind = 'page'`).
- `#tag` — a single token with no whitespace; creates the page if missing.

Spans inside inline code (`` `…` ``) and fenced code are skipped — a code sample must not create a page.
Link aliases and `#[[multi word tags]]` are not supported in the first build. Extraction replaces that
block's derived rows wholesale, so deleting a link removes it.

The scanning itself is `markdown::scan` below; extraction keeps only the page-naming links and drops
markdown links, which point outside the graph. An image reference creates no page and no `block_link`
row; it feeds `block_asset` instead, and only when its bytes are stored.

## Markdown

`markdown` is the crate's one reading of block text, and everything that needs to know what a block means
asks it: `scan` returns styled spans, the links and tags with the byte ranges they occupy, and the fences
with their language and code. Spans are style *flags* — dim, bold, italic, strike, code, heading, link —
so nesting composes (italic inside bold) and a caller picks what to do with each.

Two rules make the rest of the app possible: syntax marks are their own dim spans, so a rendered view can
drop them while the raw text keeps them; and `to_html` / `to_html_block`
render a block as escaped HTML with the marks gone and links carrying `page:<name>` or their URL — one
line for a summary row, line breaks kept for a block at rest, where a fence has to stay a block of code.
Every character of the note is escaped there, so nothing a note says can become markup.

Four queries serve the editor's own behaviour: `in_fence` says whether a caret sits inside a fence (on the
line that opened it or in its body, not on the line that closes it), which is what makes Enter continue a
code block instead of starting a new one; `raw_position` translates a caret counted in the *rendered* text
back to the raw one, because a block at rest is clicked in text that has no marks in it; `link_at`
finds the link under a click; and `open_completion` finds the unclosed `[[` or `#tag` token under the
caret outside code, returning its kind, the byte range to replace, and the query — `open_link` is the
same answer narrowed to links. A `#` inside an unclosed `[[` stays part of that link's query.

An image reference `![alt](target)` outside code is scanned as its own span kind: the marks are dim and
the alt carries the image flag. `scan` returns the references in order, classified as stored
(`asset:<sha256>`), remote (`http(s)`, rendered as its alt and never fetched), or a folder path
(`../assets/<file>`, `./assets/<file>`, `assets/<file>` — the spellings import resolves). A
`![alt](target)` whose target is none of those — a malformed `asset:` hash, a target with spaces, a
path outside `assets/` such as `foo.png` — is plain text, consumed whole: it is not an image, not a
link, and shows literally. A block at rest omits only a reference whose bytes are stored — the drawn
image below the line represents it, and the spaces at the join collapse to one — while a remote,
folder, or dangling reference shows `[alt]` in the line (`[Image]` when the alt is empty), since no
picture below represents it. That is why `to_html_block(text, colours, stored)` and
`raw_position(text, rendered, stored)` take a `stored: &dyn Fn(&str) -> bool` predicate answering
whether an `asset:` hash is in the store (the bridge builds it from `block_images`): the rendering
and the caret mapping must agree on which references are hidden, and a click inside a bracketed alt
lands in the alt text. A one-line summary (`to_html`), a search row (`to_html_marked`, whose mark
applies inside the alt), and a board card (`to_html_card`, line breaks kept) bracket every reference.
`searchable_text` is the projection the index reads: the text with each reference replaced by its alt;
a search snippet finds its match in that projection, maps it back to raw offsets, and never cuts a
reference in half.

Offsets are bytes, as Rust slices are. UTF-16 positions — what a Qt text document counts in — are the
bridge's business, not this crate's.

## Migrations

`PRAGMA user_version` is the schema version. On open, the pending steps run in order; each step's SQL and the `user_version` it claims commit in one transaction, so a failure leaves the file at the last version that fully applied and a retry does not meet a half-created schema. Before an older file's first step, `Store::open_with_migration_backup` writes `pre-migration-v<from>-to-v<to>-<timestamp>-<pid>.db` into the backups folder with `VACUUM INTO`; if that copy cannot be written, the upgrade does not run. A
file whose version is **newer** than the binary supports is refused with an error rather than opened —
better a clear refusal than a silently damaged graph. Opened files run `PRAGMA foreign_keys = ON` and WAL.
The `tests/fixtures/v1.sql` through `v8.sql` pin the older schemas, and `tests/migrations.rs` upgrades
them all, refuses a newer file, and proves a failed step rolls back — including the v6→v7 step keeping a
remote marking as remote and an unmarked row as unclassified, the v7→v8 step mapping `DOING` and a
dated plain row to `TODO` while keeping a `DONE` row done, and the v8→v9 step keeping boards and
settings while backfilling the searchable projection from a hand-typed reference's alt text.

## Backups

`backup_into` copies the live database with `VACUUM INTO` under `<target>.tmp`, renames it into place, and
only then drops the previous target. A failure leaves the previous copy untouched. The policy — which
names, how many of each kind — lives in `lognotes-qt`'s `backup` module; core only guarantees that a copy
is consistent and that writing one cannot destroy the one it replaces.

`Store::should_vacuum(freelist_count, page_count)` is the pure freelist threshold: a vacuum is due only
when `freelist_count` is strictly more than one fifth of `page_count`; at or below that threshold the file
is left alone. `Store::freelist_count` and `Store::page_count` expose SQLite's `PRAGMA freelist_count` and
`PRAGMA page_count`. `Store::vacuum` runs a plain `VACUUM` and truncates the WAL checkpoint so the file
shrinks on disk while the connection stays open, keeping the graph, layout, and WAL journal mode and making
no schema or `auto_vacuum` change. `Store::vacuum_if_needed` checks the threshold and runs it only when
due. `lognotes-qt` calls the check only at open, after a freshly written daily backup has passed
`quick_check` and before the first snapshot; it is skipped after a failed, unverified, or unwritten backup,
never runs mid-session, and a vacuum failure is logged without stopping the notes from opening.

## Export and import

`export_markdown(store, directory)` and `import_markdown(store, directory, mode)` move a whole graph through
the folder of Markdown Logseq 0.x writes: `pages/<name>.md` and `journals/YYYY_MM_DD.md`, one bullet per
block, two spaces per level, the marker after the dash, and `SCHEDULED: <date>` on its own indented line. The
point is that the notes stay readable without this app, so the writer emits the shape Logseq reads and the
reader accepts the shapes a real Logseq folder holds: tabs or spaces at any step, `id::`/`collapsed::`
properties (ignored), single-colon `DEADLINE:` lines (ignored), multi-line blocks whose continuation lines
keep their own indentation, and the extra markers (`LATER`, `WAITING`, `DOING`, `NOW`, `CANCELED`,
`CANCELLED`) mapped onto the two task states this app keeps: `TODO`, `LATER`, `WAITING`, `DOING` and `NOW`
import as open tasks, `DONE`, `CANCELED` and `CANCELLED` as done tasks, and a bullet carrying `SCHEDULED:`
with no marker imports as an open task with that date. Export writes only `TODO` and `DONE` plus
`SCHEDULED: <date>` when a date is set; it never writes `DOING`.

Import reads and parses every file before it writes, then applies the whole folder in one transaction and
records it as one undo step. `ImportMode::Merge` replaces the blocks of every page or day the folder names
and leaves the rest alone, so re-importing the same folder is idempotent; `ImportMode::ReplaceAll` clears
every block first and leaves pages the folder does not name as empty addresses. A bullet lands under the
nearest shallower block using the store's own order keys, and page creation stays outside the undo history
because a page is an address. A page name is escaped into a file name (`/` → `%2F`, `:` → `%3A`, `\` →
`%5C`) and decoded on the way back.

A board also writes `boards/<name>.excalidraw` beside its page file, and an import reads it when the page
carries the board marker; a marked page with no file opens empty and an unreadable document stops the import
before writing. A marked page file that carries bullets is refused with `BlockOnBoard`, naming the file
relative to the imported folder (with `/` separators on every platform) and saying to remove the bullets or
import it as a plain page. That refusal happens in `read_folder`, before `import_pages` opens its
transaction, so one bad file leaves every page, block and board row untouched; a marked page with no
bullets still becomes a board. The document and the page write in the same transaction and the same undo
step.

A marked journal day writes its mode as the first line of its file, before the bullets, in the one
`remote-work::` property: done remote as `remote-work:: true` (the spelling older builds wrote), done
office as `office`, and a future day's mode with a ` planned` suffix (`remote planned`, `office planned`),
judged against the export day. A day with no saved mode carries no such line, and a day with a saved mode
but no page row — a plan never written — exports as a property-only file so the plan travels. The reader
looks for the property before the block parser and accepts `true` or `remote` (each with or without
` planned`) as
remote and `office` (likewise) as office, mapping both onto the one mode for the file's date; a file
without it imports as no saved mode. The mode is applied through `Action::SetDayMode` in the same
transaction and the same undo step as the day's blocks.

Images travel with the folder: export writes each referenced asset once as `assets/<hash>.<ext>` and
rewrites the reference to `../assets/<hash>.<ext>`; a dangling reference is written unchanged, an
unreferenced asset is not written, and both outcomes are counted in `Moved` (`images`,
`images_missing`). Import resolves `../assets/<file>` (and `./assets/`, `assets/`) against the folder
with the same validation as a paste — the file name is percent-decoded first (`%20`-style escapes
Logseq writes are undone) and then refused unless it is one flat file name, so `..%2F`/`..%5C`
spellings cannot walk out of `assets/` — rewrites a stored image to `asset:<hash>`, and keeps a
missing or refused file's original
text, counted and never fatal. The bytes land inside the import transaction, before the blocks that
reference them.

The round trip is tested as one test rather than as two halves: a graph with an open task, a scheduled
task, a done task, a nested child, a link and a four-line code block is exported, imported into an empty
store, and compared. Separate tests cover the marker mapping and a dated unmarked bullet, page-level merge
and its idempotence, replace-all with one undo, a board document round trip, and an unreadable page or
document failing before anything is written.

## Errors

One typed error enum — `NotFound`, `InvalidPosition` (no key fits between the neighbours),
`BadOffset` (not on a character boundary), `BadDate`, `BadPageName`, `BadRenameName`, `PageExists`,
`PageNotFound`, `PageHasLinks`, `BlockOnBoard` (a board cannot hold blocks; names the page or the
import file), `InvalidConsolidation` (a project write was refused before changing anything),
`SchemaTooNew`, `UnsupportedImage` (not PNG/JPEG/WebP/GIF by magic), `ImageTooBig` and
`ImageTooManyPixels` (the attach caps, with the numbers), `Storage` (wrapped sqlite error), `Backup`
(a copy or an export could not be written). No panic on any input the bridge can pass. Every variant carries enough context to name
the offending page or block in a UI message.

Dates are validated by round-trip, not by `parse` alone: chrono accepts `2026-4-3`, and a store that
silently treats it as a second spelling of `2026-04-03` would hand out two keys for one day.

## Testing

`cargo test` against an in-memory database, no Qt and no fixtures on disk — which is only possible because
this crate has no Qt dependency.

Covered today: sibling order holds through insert, indent, and outdent; a subtree delete restores exactly
once with one undo, including its order keys; `split_block` is one history entry and refuses an offset
inside a character; undo crosses days in the order the edits were made; a no-op command records no history;
reading a day never creates it; journal pages are unique per date; malformed dates are refused.

Also covered from the task capability: the two task states (`TODO` and `DONE`) and an old `DOING` read as
open; scheduling an untasked block marking it `TODO`; clearing a date keeping the marker; one undo removing
both the date and the auto-marker; removing a task clearing marker and date in one undo step; and the shared
overdue rule (open scheduled before today only, never a done task). The agenda boundaries hold at `today`,
`today + 7` and `today + 8`, overdue rows are flagged and sorted first, and a `DONE` block leaves the
agenda.

Also covered: `[[links]]` and `#tags` creating pages; a link becoming a linked reference and disappearing
when the link is removed; a plain mention appearing once, never duplicating a linked block, and matching
whole words only; mentions not creating pages; `pages()` listing named pages and written journal days; and markers
and scheduled dates surviving a reindex.

Covered from this capability: folding hides children, survives a
reopened store, and is not an undo step. Renaming rewrites links and tags outside code as one step, and
deleting refuses while a link remains and restores the page and its blocks on undo.

Project consolidation has its own test file: explicit journal roots with children and ancestor framing;
the project page, `[agent]` subtrees, and plain mentions excluded; the digest section's last date and human
notes; a folded digest still read in full; malformed and duplicate sections; one consolidation writing the
brief, timeline, last date, and today's task root; one undo restoring both pages; idempotent timeline and
task writes; dedupe across earlier days; closing only agent-owned tasks; self-link, future-date, journal
target, provenance, and no-op refusals; and the schema version staying at 9.

Markdown is covered separately in `markdown`'s own tests: each syntax's spans and their dim marks, nested
emphasis, an unclosed marker staying plain, `snake_case` not italicising, links and tags with their
ranges, a tag stopping at punctuation, a fence collecting its lines and hiding the links inside them, a
fence still being typed, and every span landing on a character boundary. `to_html` is covered for
escaping (a note containing markup shows that markup), dropped marks, one line per block, and
`page:`/URL hrefs; `to_html_block` for keeping a fence's lines. `link_at` resolves a click to the link
under it, `in_fence` covers both edges of a fence and one that was never closed, and `raw_position` maps a
rendered caret back past the marks, in UTF-16 units and across an emoji.

`code` has its own tests: each family's comments, strings, keywords and numbers; a triple-quoted Python
string spanning lines; SQL keywords in any case; a stray quote stopping at its line; tokens never overlapping
or splitting a character. The block renderer is covered for a known-language fence being coloured, an unknown
one staying plain, and `<script>` inside a fence still being escaped.

The sidebar and the settings have their own file too: a page starred and unstarred, favourites listed
by name with journals excluded, recents ordered newest-first and a re-opened page moving back to the top,
the cap, a journal day never counted as a recent page, a setting written and read back, and the check
that starring and visiting leave undo untouched.

`to_html_marked` renders a block like `to_html` with one byte range picked out behind it. The mark is applied
where the text is escaped, never by cutting the string first: a match inside a `[[link]]` would otherwise
split it into two unclosed halves and the link would stop being one. That is what a search result shows so
you can see why it matched.

Completion candidates have their own file: levels beating recency, recency beating alphabetical order
inside a level, an empty query leading with recency, the limit capping names but not the total, tags
offering only single-token names (written days included), and case-insensitive matching.

`search` has its own file: page ranking (exact, prefix, anywhere, capped, journals excluded), a half-typed
word already matching block text, a block hit naming the page it lives on, blocks on a board page excluded
from the hits and from the total while the board stays a page hit, an empty answer for a query that matches
nothing, a long block shown as a window around the match, and a query full of punctuation that must answer
rather than fail — the query is quoted, so none of it becomes FTS syntax.

Images have their own file: attaching inserts the reference and stores the bytes once, attaching
nothing records no undo step, a refusal (renamed file, SVG, oversized, too many pixels, a bad caret)
changes nothing, undo removes the reference while the bytes wait for the startup sweep,
delete-and-undo keeps the image, the alt text is searchable and the hash is not with the snippet
highlighting the alt and never cutting a reference, a dangling reference stays editable and reports
missing, derived rows follow a split, a rename, and an edit to another hash (the old image then
sweeps on reopen), `block_images` keeps text order and duplicates, the backup carries the bytes,
export writes `assets/` and counts the dangling, the round trip preserves the image, and a Logseq
folder imports with missing, refused, and traversal-spelled files counted. The scanner and the header
validation are unit-tested beside their code: reference order, code exclusion, remote, folder, and
dangling alt rendering at rest, a malformed or non-`assets/` target as plain text with no link, the
hidden stored reference with its one-space join and caret mapping, empty alt, the board card's
bracketed alt, and each format's dimensions read from its header.
