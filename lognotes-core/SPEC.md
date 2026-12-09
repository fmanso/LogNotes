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

CREATE TABLE block (
  id             INTEGER PRIMARY KEY,
  page_id        INTEGER NOT NULL REFERENCES page(id) ON DELETE CASCADE,
  parent_id      INTEGER REFERENCES block(id) ON DELETE CASCADE,  -- NULL = top level of the page
  order_key      TEXT NOT NULL,             -- fractional key, unique among siblings
  content        TEXT NOT NULL DEFAULT '',
  marker         TEXT CHECK (marker IN ('TODO', 'DOING', 'DONE')),  -- NULL = plain block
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

CREATE VIRTUAL TABLE block_fts USING fts5 (content, content = 'block', content_rowid = 'id');
```

**v3** adds `page.favourite`, `page.visit_order` and a `setting` table. A page can be starred for the
sidebar; it remembers the order it was opened in as a *counter*, not a clock — two pages opened in the
same millisecond still have a definite order, and a clock that jumps backwards cannot reshuffle the
list; and the app keeps its own settings (the theme) in the same file as the notes, so the notes and the
app's settings share one file. Starring and visiting stay outside the undo history: a star is
not an edit to a note, and neither is opening one.

**v4** adds `board`, `node`, and `edge`. A board is a named page with a canvas. A node is a card or a
shape; a card points at `own_block_id` (a block on the board page) or `portal_block_id` (a block on another
page), never at both, and never stores text. A shape has a `shape` kind and a short `text` label. An edge
joins two nodes of one board; the composite foreign keys make a cross-board edge unrepresentable. The
triggers refuse a card that owns and portals at once, a block twice on one board, a board on a journal day,
and an owned or portal card whose block is on the wrong page. `z_key` is the same fractional order key as
a block's, unique per board. The step is additive.

Two conventions the schema encodes deliberately:

- **Dates are text in `YYYY-MM-DD`.** Lexicographic order is calendar order, so range predicates stay
  plain string comparisons and no timezone ever enters the store. `scheduled_date` is independent of
  `marker` — a scheduled block that is not a task is legal, and the agenda rule decides what to list.
- **`block_fts` is an external-content FTS5 table over `block.content`**, kept current by the three
  triggers in schema v2 (`insert`/`delete`/`update OF content`) plus a one-off rebuild. This reverses this
  document's earlier note that the store would maintain it by hand: for external-content FTS5 the special
  `'delete'` command needs the *old* text, which only the trigger has. A v1 database upgrades in place.

## Commands

Every command validates, applies in one transaction, refreshes the derived rows it touches
(`block_link`, `block_fts`), and returns the snapshot its caller should render. Nothing half-applied is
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
| `insert_block(page, after, content)` | New block as the next sibling of `after` (or last child), with a key between its neighbours. |
| `update_content(block, content)` | Re-extracts links and reindexes text. |
| `split_block(block, offset)` | One command for Enter mid-block: keeps the text before `offset`, moves the rest into a new sibling. Splitting and inserting separately would show up as two undo steps. |
| `cycle_marker(block)` | Walks the marker cycle none → TODO → DOING → DONE → none. It lives here, not in the view, so a checkbox, a shortcut and the agenda cannot disagree about the order. |
| `set_marker(block, marker)` | Sets or clears the marker directly — what the agenda's checkbox uses to mean "done", as opposed to "next marker along". |
| `set_marker_with_content(block, marker, text)` | The marker and a rewritten text, as one undo step: what a slash command does when it takes the token it replaced out of the text at the same time. |
| `set_scheduled(block, date)` | Sets or clears the scheduled date. Scheduling a block that is not a task also marks it TODO, in the same composite action, because the agenda lists tasks and a date on an untasked block would silently never appear. |
| `set_scheduled_with_content(block, date, text)` | The same date rule with a rewritten text, again as one step. |
| `indent(block)` / `outdent(block)` | Re-parents within the same page, keeping a valid key among the new siblings. |
| `delete_block(block)` | Removes the block and its subtree. |
| `set_favourite(page, bool)` | Stars or unstars a page. Outside the undo history. |
| `record_visit(page)` | Records that a page was opened, by bumping a counter. Outside the undo history. |
| `set_collapsed(block, bool)` | Persists fold state. Outside the undo history. |
| `apply_consolidation(request)` | Writes one project digest (brief, timeline, last-consolidated date) and its agent tasks as a single composite action. Validates the target, dates, self-links, duplicates, task provenance, and text size before writing. Returns the through date, source days, counts, and block ids. |
| `create_board(name)` | Finds or creates a named page and attaches a board to it. A page with blocks converts and keeps them as owned cards. A journal day is refused. Creation is outside undo, like page creation. |
| `board_snapshot(page)` | Materialises a derived node row for every owned block that lacks one, then returns visible nodes and edges with rendered text and resolved routes. Idempotent; the materialisation is outside undo. |
| `add_owned_card(board, parent, after, text, frame)` / `add_card_with_block(board, text, frame)` | Inserts a block on the board page and an authored card at `frame`, as one undo step. |
| `add_owned_note(board, text, frame)` | The same, with the note fill. |
| `add_portal(board, block, frame)` | Points a card at a block on another page. A block already on the board returns its existing node. Refuses a block on the board page. |
| `add_shape(board, kind, frame)` | Adds a rectangle, ellipse, or diamond with a short label, as one undo step. |
| `set_frames(frames)` / `resize_node(id, frame)` | Sets authored frames and flips an owned card from derived to authored. The inverse restores the old frames and sources. |
| `set_node_text(id, text)` / `set_node_style(id, style)` | Sets a shape label (one line, at most 120 characters) or a node's theme-role style, as one undo step. |
| `repoint_card(id, block)` | Relinks a detached or attached card. A block on the board page makes it owned; a block elsewhere makes it a portal. |
| `remove_nodes(ids)` | Deletes selected nodes. An owned card deletes its block; a portal or shape deletes only the node. One undo restores blocks, cards, frames, and edges. |
| `add_edge(board, from, to)` / `set_edge_label(id, label)` / `set_edge_style(id, style, arrow)` / `remove_edges(ids)` | Directed, labelled connections. A self-edge and a duplicate ordered pair are refused; one gesture, one undo step. |
| `arrange_board(board)` | Returns every owned card to the derived layout and leaves portal cards and shapes in place. One undo step. |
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
| `references(page)` | `ReferenceRow`s: blocks that link this page (`ReferenceKind::Linked`, from `block_link`) followed by plain mentions (`Mention`, from `block_fts`, minus the blocks that already link, matched on whole words). Each row carries the block's own page name and journal date. |
| `day(date)` | `JournalDay`: the day's blocks, or an empty block list with no page id when the day was never written. |
| `pages_by_favourite()` | The starred pages, by name — the sidebar's Favourites. Journal days are never among them. |
| `recent_pages(limit)` | Named pages ordered by `visit_order`, newest first — the sidebar's Recent. Ordering is exact because it is a counter, not a timestamp. |
| `is_favourite(page)` | Whether a page is starred, for the star in its header. |
| `setting(key)` / `set_setting(key, value)` | The app's own settings, `theme` today. A missing key is `None`, not an error. |
| `board_of_page(page)` / `board_by_name(name)` | The board row, or none. A page without a board is not a board. |
| `board_snapshot(page)` | `BoardSnapshot`: the page id and name, background, world size, visible `NodeRow`s in `z_key` order, and `EdgeRow`s with clipped endpoints and a label anchor. Owned cards without an authored frame use the derived layout; portal cards, shapes, and detached cards keep their frames. |
| `search(query, page_limit, block_limit)` | `SearchResults`: pages and written days whose name contains the query — an exact name first, then a prefix, then anywhere, alphabetical within a rank — and blocks whose text matches it through `block_fts`, ranked by bm25. Each block hit carries its page's name or journal date, a window of its text around the match, and where inside that window the match sits; `total` counts every match, not only the capped ones. |
| `page_of_block(block)` | The page a block belongs to — what the view needs to show a block a search found. |
| `project_context(page, since?, full?)` | The named project page, its digest section and last-consolidated date, its human notes, the explicit journal source roots with their ancestor framing and subtrees, the agent's own tasks, and the human open tasks. The project page and any `[agent]` task subtree are excluded; plain mentions are not sources. `since` filters by journal day; `full` ignores it. `nothing_new` is true when the newest source is not later than the last-consolidated date. |
| `journal_days_ending_at(date, count)` | `count` dates ending at `date`, newest first — the chunk the column loads. |
| `agenda(today, horizon_days = 7)` | `AgendaRow`s: blocks with a marker in (`TODO`, `DOING`) and a `scheduled_date` up to `today + horizon`, **including past dates**, ordered by `scheduled_date` then page then order key. Each row carries the block, its owning page's name and journal date, and an `overdue` flag computed against `today` — so no caller has to compare dates itself. |
| `references(page)` | Explicit references from `block_link`, plus plain mentions from `block_fts` matched on `name_key` as whole words and excluding blocks already listed. |

The agenda rule and its unconfirmed parts are recorded in `lognotes`; this module implements them and
does not redefine them. The same holds for the invariant that a flat, depth-carrying row list is the shape
both `page_blocks` and `agenda` return — it is what lets one QML model render every view.

## Boards

A board is a view over a page, not a second document. Its own blocks are owned cards; a portal card points
at a block on another page. The text is always the block's, so editing a card is an ordinary block update
and links, markers, schedules, search, and export keep working.

The first board snapshot materialises a `frame_source = 'derived'` node for every owned block that lacks
one. `board::layout` places those rows in one column per depth, in pre-order, pushing a card below an
authored frame that it would overlap. A moved or resized owned card becomes `authored` and stops moving on
its own; `arrange_board` flips it back. The layout is pure and lives in `board.rs`, not in QML.

`board::route` clips the centre-to-centre segment against both frames; `board::hit_test` and
`board::nodes_within` test the same frames. The canvas and `board::svg::document` call the same path
helpers, so the picture on screen and the exported SVG cannot disagree. Selection, zoom, and pan are view
state; they never enter the store or undo.

A delete captures the board rows before the block cascade: an owned card and its edges are re-inserted on
undo, and a portal card on any board is reattached to its restored block. `DeletePage` carries the board,
its nodes, and its edges. One gesture is one `Action`, so a drag, a connect, and a delete each cost one
`Ctrl+Z`.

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
composite undo action. Validation happens before the first write: named page only, ISO through date not in
the future, dated timeline entries, sourced tasks, no self-link, one digest section, and a bounded payload.
No schema change backs any of this; the digest and tasks are ordinary blocks.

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
markdown links, which point outside the graph.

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

Three queries serve the editor's own behaviour: `in_fence` says whether a caret sits inside a fence (on the
line that opened it or in its body, not on the line that closes it), which is what makes Enter continue a
code block instead of starting a new one; `raw_position` translates a caret counted in the *rendered* text
back to the raw one, because a block at rest is clicked in text that has no marks in it; and `link_at`
finds the link under a click.

Offsets are bytes, as Rust slices are. UTF-16 positions — what a Qt text document counts in — are the
bridge's business, not this crate's.

## Migrations

`PRAGMA user_version` is the schema version. On open, the pending steps run in order; each step's SQL and the `user_version` it claims commit in one transaction, so a failure leaves the file at the last version that fully applied and a retry does not meet a half-created schema. Before an older file's first step, `Store::open_with_migration_backup` writes `pre-migration-v<from>-to-v<to>-<timestamp>-<pid>.db` into the backups folder with `VACUUM INTO`; if that copy cannot be written, the upgrade does not run. A
file whose version is **newer** than the binary supports is refused with an error rather than opened —
better a clear refusal than a silently damaged graph. Opened files run `PRAGMA foreign_keys = ON` and WAL.
The `tests/fixtures/v1.sql` and `v2.sql` files pin the older schemas, and `tests/migrations.rs` upgrades
both, refuses a newer file, and proves a failed step rolls back.

## Backups

`backup_into` copies the live database with `VACUUM INTO` under `<target>.tmp`, renames it into place, and
only then drops the previous target. A failure leaves the previous copy untouched. The policy — which
names, how many of each kind — lives in `lognotes-qt`'s `backup` module; core only guarantees that a copy
is consistent and that writing one cannot destroy the one it replaces.

## Export and import

`export_markdown(store, directory)` and `import_markdown(store, directory, mode)` move a whole graph through
the folder of Markdown Logseq 0.x writes: `pages/<name>.md` and `journals/YYYY_MM_DD.md`, one bullet per
block, two spaces per level, the marker after the dash, and `SCHEDULED: <date>` on its own indented line. The
point is that the notes stay readable without this app, so the writer emits the shape Logseq reads and the
reader accepts the shapes a real Logseq folder holds: tabs or spaces at any step, `id::`/`collapsed::`
properties (ignored), single-colon `DEADLINE:` lines (ignored), multi-line blocks whose continuation lines
keep their own indentation, and the extra markers (`LATER`, `NOW`, `WAITING`, `CANCELED`) mapped onto the
three this app keeps.

Import reads and parses every file before it writes, then applies the whole folder in one transaction and
records it as one undo step. `ImportMode::Merge` replaces the blocks of every page or day the folder names
and leaves the rest alone, so re-importing the same folder is idempotent; `ImportMode::ReplaceAll` clears
every block first and leaves pages the folder does not name as empty addresses. A bullet lands under the
nearest shallower block using the store's own order keys, and page creation stays outside the undo history
because a page is an address. A page name is escaped into a file name (`/` → `%2F`, `:` → `%3A`, `\` →
`%5C`) and decoded on the way back.

The round trip is tested as one test rather than as two halves: a graph with a marker, a schedule, a nested
child, a link and a four-line code block is exported, imported into an empty store, and compared. Separate
tests cover page-level merge and its idempotence, replace-all with one undo, and an unreadable page failing
before anything is written.

## Errors

One typed error enum — `NotFound`, `InvalidPosition` (no key fits between the neighbours), `BadOffset`
(not on a character boundary), `BadDate`, `BadPageName`, `BadRenameName`, `PageExists`, `PageNotFound`,
`PageHasLinks`, `InvalidConsolidation` (a project write was refused before changing
anything), `SchemaTooNew`, `Storage` (wrapped sqlite error), `Backup` (a copy or an export could not be
written). No panic on any input the bridge can pass. Every variant carries enough context to name the
offending page or block in a UI message.

Dates are validated by round-trip, not by `parse` alone: chrono accepts `2026-4-3`, and a store that
silently treats it as a second spelling of `2026-04-03` would hand out two keys for one day.

## Testing

`cargo test` against an in-memory database, no Qt and no fixtures on disk — which is only possible because
this crate has no Qt dependency.

Covered today: sibling order holds through insert, indent, and outdent; a subtree delete restores exactly
once with one undo, including its order keys; `split_block` is one history entry and refuses an offset
inside a character; undo crosses days in the order the edits were made; a no-op command records no history;
reading a day never creates it; journal pages are unique per date; malformed dates are refused.

Also covered from the task capability: the marker cycle in order; agenda boundaries at `today`, `today + 7`
and `today + 8`; overdue rows flagged and sorted first; a `DONE` block leaving the agenda; scheduling an
untasked block marking it TODO; clearing a date keeping the marker; and one undo removing both the date and
the auto-marker.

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
target, provenance, and no-op refusals; and the schema version staying at 3.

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

`search` has its own file: page ranking (exact, prefix, anywhere, capped, journals excluded), a half-typed
word already matching block text, a block hit naming the page it lives on, an empty answer for a query that
matches nothing, a long block shown as a window around the match, and a query full of punctuation that must
answer rather than fail — the query is quoted, so none of it becomes FTS syntax.
