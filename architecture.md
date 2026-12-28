---
id: architecture
type: architecture-design
status: active
title: LogNotes architecture
parent: lognotes
tags: [rust, qt6, sqlite, cxx-qt]
---

# LogNotes architecture

How the goal in `lognotes` is met: a Rust core owning the data, a thin Qt/QML layer owning the screen,
and one SQLite file as the only source of truth.

## Drivers

- **The database is canonical** (`lognotes`): every read and write goes through the store; there is no
  Markdown mirror, no second copy to reconcile.
- **The UI must not be able to corrupt the model.** Block order, page ownership, and derived indexes are
  the core's business; the interface only sends commands.
- **Windows and Linux from one tree**, with no platform-specific code paths.
- **Small enough to own.** Every layer here has to be one a single person can hold in their head, so the
  number of moving parts stays minimal — no server, no sync engine, no plugin host.

## Shape

```mermaid
flowchart LR
  qml[QML views<br/>journal · page · agenda] -->|commands + model binding| bridge[cxx-qt bridge<br/>QObject models, worker thread]
  bridge -->|typed calls| core[lognotes-core<br/>model · store · queries · markdown]
  core --> db[(SQLite file)]
```

Two crates enforce the boundaries — the crate edge *is* the rule:

- **`lognotes-core`** — pure Rust: block/page model, SQLite store, tree ordering, link extraction, the
  agenda query. No Qt types, so its logic is testable with `cargo test` on a machine with no Qt installed.
- **`lognotes-qt`** — the cxx-qt bridges (QObjects exposed to QML), the QML resources, and the binary.
  The only crate that links Qt.

QML never sees SQL, rusqlite types, or a database handle: it binds to models the bridge exposes and calls
commands on them. Core never sees QML. Anything the UI needs computed is a named query in core, not a
filter written in QML.

An optional `lognotes-mcp` binary translates an agent's MCP over stdio into loopback requests to the
running app. It never opens the database: the app writes, the worker reindexes links, and one undo takes
back a whole project consolidation. The bridge is local-only and token-authenticated, and the app must be
running for it to answer.

## Decisions

**Pages and blocks stay two kinds of thing.** One `page` row owns an ordered tree of `block` rows; a block
belongs to exactly one page. Logseq 2.x unifies them into nodes, and that unification is part of what the
maker walked away from — pages have names, journals have dates, blocks have parents, order, a task marker,
and a scheduled date. Keeping them separate keeps each table honest.

**Block order is a fractional key, not an integer.** A sibling holds a sortable text key between its
neighbours, so insert and indent rewrite one row instead of renumbering the remaining siblings.
The cost — key growth on repeated mid-inserts — is invisible at personal-note scale.

**Links are derived, never authored.** On every block write, core extracts `[[page]]` and `#tag`
references into a link table and creates pages that don't exist yet. A block's text is the only truth
about what it links to; the link table can be dropped and rebuilt from it at any time.

**Markdown is read from the text, never stored beside it.** One scanner in core turns a block's text into
styled spans, links and fences. A block at rest draws them as escaped HTML — marks gone, links live — and
clicking it swaps in a plain-text editor: one weight, one colour, one size, the marks visible as the
characters they are. Styling is therefore something only the *reader* sees, which keeps the editor exactly
as inert as it was before markdown existed — no character formats to fight the caret or the undo stack —
and the click that switches forms is translated from a caret in the rendered text back to the raw one
rather than guessed.
The rejected alternatives are what make this the decision it is — a rich-text document, or a second
styled copy of the text, would each give the app two truths about a block that can drift apart, and put
the caret and the saved text at the mercy of a renderer.

**The app's own settings live in the database.** A `setting` table holds the theme beside the notes, so there
is still one file to back up and nothing to keep in step. The cost is that the theme is unknown until the
store answers, so the window fades in on the first snapshot rather than appearing light and turning dark.
Custom themes are data in the same table — the active id in `theme`, the themes themselves as one JSON
value — and the bridge resolves them onto any built-in base: there are ten built-ins, Light and Dark
unchanged and pixel-identical, plus eight fancy ones (Sepia, Sakura, Nord, Forest, Tokyo Night,
Catppuccin, Rose Pine, Leonida Sunset) at Comfortable density, so the palette has one source every
surface (window, rendered HTML, diagrams, board) derives from. A custom theme inherits every token it
does not override from its base's table. Density is a theme token beside the colours, and so is a
custom theme's note font; a fancy built-in instead carries a preset family that activation writes to
the legacy `font_family` setting, where the font picker also writes under any built-in. A stored theme
setting that cannot be read falls back to Light in memory and is left as stored, which is also what an
older binary does with a fancy id it does not know.

**Code is lexed, not parsed, and coloured by the resolved palette.** A fence's language picks one of six
families in core's `code` module, and a lexer — not a parser — turns its body into keyword, string, comment
and number runs. That is why it never fails on odd input: an unterminated string stops at the end of its
line, so a stray quote cannot paint the rest of a fence. The colours are passed into the renderer from the
bridge's resolved theme, because Qt's rich text accepts colours inline only and the palette belongs in one
place beside the rest of the view's colours.

**Search is a query, not a screen.** The quick switcher asks core for pages whose name matches and blocks
whose text does; the ranking — exact name, then prefix, then FTS5's bm25 over the one full-text index —
lives beside the data, and the view only draws the rows. That index was already there for plain mentions,
so search added a query rather than a second way to look at the graph.

**A diagram is derived data with a name.** A ```mermaid fence is rendered to SVG on the worker thread and
cached in the OS temp directory under a hash of its own content, so a snapshot — which happens after every
edit anywhere — redraws nothing that has not changed, and a wiped cache costs one redraw.

**An image's bytes live in the database, addressed by content.** A block carries `![alt](asset:<sha256>)`
in its text; the bytes are a BLOB row under that hash, so the same screenshot pasted twice is one row and
the one-local-file invariant — backup, restore, migration copy — holds unchanged. The folder shape exists
only at the export boundary (`assets/<hash>.<ext>`, the Logseq form). For the view, the worker materialises
a cache file under the app data directory (`cache/assets/`, not the OS temp dir: work screenshots are not
derived data to scatter) and hands over a `file://` URL, the diagram pattern with a deliberate address.
Orphaned assets are swept on startup, never mid-session, so undoing a delete restores its images. The
cache is bounded to about 200 MB: at startup and after materialising a new file, the oldest-modified
cache files whose asset is still stored and that no visible preview or pending payload references are
removed until the total fits, so every removed file regenerates on demand. Settings reports the stored
image count and BLOB bytes, the cache size, and the backup count and total — the backup total measuring
the same folder bytes the retention ceiling enforces — refreshed on the worker when Settings opens and
after a backup or restore.

**One background worker thread owns the connection.** The bridge marshals every command to it and hands
the UI an immutable snapshot of rows. This keeps the GUI thread off the disk, and gives a single writer,
which removes the multi-writer contention that a UI thread plus background jobs would otherwise create.
Snapshots are cheap because a journal page is one page's rows, not the graph.

As built, a command travels QML invokable → channel → worker; the worker applies it, re-reads the loaded
days, and posts the rows back with Qt's own thread marshalling before the model is touched. Every command
answers with a full snapshot rather than a delta — at personal scale the difference is a few hundred rows,
and it removes any chance of the view drifting from the store. The concrete model surface lives in
`lognotes-qt`.

**A date is a name for a journal day.** A link whose text is a strict `YYYY-MM-DD` date resolves to that
day's journal page instead of creating a plain page beside the calendar — and so does opening that name, or
finding it in the switcher. One rule in one place (`ensure_page_on`), because the alternative is a second
kind of date-shaped page that looks like a day, sorts like a day, and holds none of it. The day's page row
is the only row a date can mean; what a view draws for it is the view's business.

**One user action is one undo step, however many rows it writes.** The store records a command's inverse
rather than its writes, so a command that needs two mutations composes them into one entry (scheduling
composes the date with the `TODO` it implies; a slash command composes the text it rewrote with the state
it set). Undo walks what the user did, not what the code did — the reason the split, the delete, and the
slash command each cost exactly one `Ctrl+Z`.

**The tree reaches QML flattened.** Views bind to a flat row list carrying a depth field rather than a
nested QObject tree: one model type serves the journal, a page, and the agenda, and QML renders a list
with indentation instead of recursing.

**Agenda is a page section, not a separate screen.** Today's journal page renders, in order: the day's
blocks, then the scheduled section, then linked references. Core supplies the scheduled blocks — a query,
not a view concern — so the same list can later appear elsewhere without reimplementing the rule.

**Remote work is a date-keyed mode, not a page column.** `journal_day(date, mode)` carries a day's saved
mode — remote, office, or no saved mode — so a day can be planned or marked before it has notes and
marking it never creates the page row a note would. The effective mode is office unless a saved remote mode
exists: there is no unclassified bucket in any count. There is no separate planned field: the date
interprets the saved mode, future meaning planned and past-or-today meaning done. The fact and the forecast
are computed once in core over calendar quarters: the fact counts written days up to today (those with no
saved mode count as office, so remote plus office is the written total), and the forecast counts the known
days (written up to today, where the office count includes those written days with no saved mode as
effective office, plus future days with a saved mode, each date once; its planned counts and remaining
unmarked days stay future-only and explicit, and known is remote plus office); the journal strip, the
statistics page, and Settings read the same snapshot values, with two decimals and no percentage when
nothing was written. The manual mark stays outside app undo; an import's modes travel in the Markdown
(`remote-work:: true`/`office`, with `planned` for a future day) and undo with the blocks. The
statistics page's quarter calendar reads one more core query: every natural day of the quarter the
bridge is showing, with its saved and effective modes and whether it was written, and counts split by
date against the echoed today. The bridge owns the calendar's offset between snapshots, so a day-mode
change never returns the calendar to today's quarter by accident; the QML surface paints the echo,
toggles a day against its effective mode, and moves shifts only once the journal is ready.

**A project digest is ordinary blocks, inside a visible contract.** The agent-owned section on a project
page is a normal heading and normal blocks, not a second store. That keeps export/import, undo, links, and
folding working without special cases. The visible contract is the boundary: the heading names the
agent-owned subtree, the tasks live under an `[agent]` root on today's journal, and the context query
excludes both the project page and those task roots. No block metadata and no schema change are needed for
v1.

**An agent is a client of the app, never a second writer.** The local MCP adapter reads the graph through
the same context query and writes through the same worker and store as the UI. Direct database access would
bypass link reindexing, undo, and the single-writer lock, so it is deliberately absent. The bridge is
loopback-only, token-authenticated, and refuses writes while an editor has unsaved focus.

**A board is a named page with an Excalidraw document.** The `board` row keeps the page identity and one
JSON text column. The canvas is Excalidraw, embedded in a Qt WebEngine view, so shapes, freehand, arrows,
frames, sticky notes, text, selection, and the canvas's own undo come from the library instead of this
codebase. A block card is an `embeddable` element named by a block id; the document stores no block text, and
a block may appear as many cards on as many boards as the user wants. Clicking a card opens the block's page
or journal day with the caret in the block. A page is never converted into a board and a board page holds
no blocks: a card points at a block on a plain page or journal day and never stores its text.

The app and the canvas meet at one `QWebChannel` bridge. JavaScript asks for the block map, saves the
document, opens a block, and asks for the relink picker; QML pushes the document, the block map, the theme,
and add/relink actions. The document save is a debounced write outside app undo, because the canvas owns its
own history. Deleting a board page captures the document, so one app undo restores the page and its canvas.
A board is never a journal day, so one rule still decides what a date means. This is the one web view in the
app; the rest stays native.

## Invariants

- A block has exactly one owning page; nesting is a tree within that page and never crosses pages.
- A page rename rewrites the explicit references in block text in the same action; deleting a page is
  refused while any block still links to it. Plain mentions are prose, not references.
- A folded block's children are omitted from the snapshot, and folding is view state: it never enters undo.
- Block text is canonical for links; the link table is derived and rebuildable from it.
- What a block looks like is derived from its text: styling never changes a character, and a diagram is
  named after the content that produced it, so both can be thrown away and recomputed.
- `scheduled_date` is a calendar date in local time, never a timestamp with a timezone — "the 14th" means
  the 14th wherever the laptop is.
- A block whose marker is `DONE` never appears in the scheduled section.
- A name that is a strict `YYYY-MM-DD` date means that journal day, wherever the name came from.
- A command that changes several rows lands as one undo step.
- The scheduled section lists open tasks (`TODO`, not `DONE`) with a scheduled date up to 7 days ahead, and
  keeps past dates listed as overdue until they are marked `DONE`. *(The 7-day horizon and the overdue
  rule are
  unconfirmed inferences from the maker's wording, recorded the same way in `lognotes`.)*
- Only the worker thread touches the connection; the UI holds snapshots, and never a handle to the data.
- One process owns a data folder: an exclusive lock is taken before the store opens, and a second launch
  reports that LogNotes is already running instead of opening a second writer.
- A view never renders note rows before the store has opened: an unreadable database shows an error, never
  an empty journal.
- The database is the only source of note state; the backups and the log are recovery copies and
  diagnostics, not a second truth. Deleting the database loses the notes; the newest backup is the way back.
- A board card stores no text and points at a block by id. The block map is a projection of the canonical
  block, rebuilt on request; deleting a block leaves its cards visible as `Missing block`, and undo restores
  the block and the cards read it again.
- A board page is a named page, never a journal day. One page has one Excalidraw document.
- The canvas owns its undo. The app's undo stack does not cross into a stroke, and saving the document is
  not an app undo step; deleting the page is one step that carries the document.

## Storage

SQLite through `rusqlite`, in WAL mode, one connection owned by the worker thread. Schema changes are
versioned with `PRAGMA user_version` and applied on open, so an older file is migrated upward in place
rather than rejected. Each version step commits with its `user_version`, and an existing graph is copied
into `backups/` with `VACUUM INTO` before the first step; if the copy fails, the upgrade does not run.
After a freshly written daily backup passes `quick_check`, open runs a plain `VACUUM` when the freelist
holds more than one fifth of the file, before the first snapshot, so deletions return space to disk
without a schema or `auto_vacuum` change. The backups folder beside the database holds daily, weekly,
manual and safety copies: daily retention covers thirty days as seven individual daily copies plus the
newest copy of each preceding three ISO weeks, and a ~4 GB folder ceiling counts every regular file in
the folder and evicts only daily and weekly copies oldest first; manual and pre-migration/pre-restore
copies keep their own count limits and are protected from the ceiling. A failed backup check freezes
pruning across restarts until a later backup passes.
Full-text search (FTS5) backs the plain-mention half of linked references; like the link table, it is an
index over block text rather than data in its own right.

The file lives in the OS application-data directory — `$XDG_DATA_HOME/lognotes` on Linux,
`%LOCALAPPDATA%\LogNotes` on Windows — so it survives reinstalls and is easy to back up by copying one file.
A v0.1.0 Windows install's `%APPDATA%\LogNotes` graph is moved there once, with its WAL sidecars and
backups, before the store opens; if that move fails, the app reports it and does not start an empty graph.
That data path is the only OS-specific surface for storage; the window chrome is the other one — the
platform flags in `main.qml`, plus a Windows-only shim for the system menu and the dark frame whose bodies
are no-ops elsewhere.

## Packaging

One source tree builds both targets: cargo drives the build, cxx-qt generates the C++/Qt glue, and Qt 6.12
(the window's expanded client area arrived in 6.9) plus a C++ toolchain are build-time requirements on both
platforms. Qt is linked dynamically, both for the LGPL terms and because the system Qt on Linux is a shared
library. Diagrams add one deployment requirement: Qt's SVG image plugin, without which a drawn diagram
silently renders as nothing.

## Out of scope

The following are absent by decision, not yet to be built: sync between devices, plugin hosting, and the
2.x features the maker does not use (queries, properties, graph view, flashcards). Boards are a named-page
canvas with cards, shapes, and edges; freehand ink is phase 2. The
Markdown bridge (`export_markdown` / `import_markdown`) exists so the canonical database is not a trap:
the graph can leave as Logseq 0.x folders and come back. The local MCP adapter is not a plugin host either:
it is a separate local client, it exists only while the app runs, and it writes through the app.
