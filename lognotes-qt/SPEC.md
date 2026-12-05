---
id: lognotes-qt
type: module-design
status: active
title: lognotes-qt — journal model and QML column
parent: architecture
tags: [rust, qt6, qml, cxx-qt]
---

# lognotes-qt

Turns store snapshots into a flat `QAbstractListModel` the journal column can render, and marshals what
the user does back to the worker thread that owns the store.

## Responsibility

One QObject, `Journal`, plus one QML window. It translates: rows for the view, commands for the core. It
holds no note data of its own beyond the rows currently on screen, and it never constructs SQL. It draws
what the text means without rewriting it: a block at rest is rendered from escaped HTML, a mermaid fence
becomes an SVG the view loads, and the editor is plain text.

## Boundary

Depends on `lognotes-core`, cxx-qt, `chrono`, the SVG path of `mermaid-rs-renderer`, and Qt's SVG plugin.
It must not own a `rusqlite::Connection`, write files beyond the diagram cache, or start a second writer.
`scripts/check-architecture.sh` runs the dependency edge in CI.

The C++ in this crate is one hand-written shim beside the generated glue: `driver_shim.cpp`, compiled only
under the `driver` feature. The store is opened *inside* the worker thread, from a path `main` publishes
before the window loads.

## Model surface

`rowCount`/`data` expose one flat list, rebuilt wholesale from a snapshot. A row's `kind` says what it is
(heading, block, placeholder, agenda header/row, page header, reference header/row, unlinked
header/row), and the roles carry text, depth, date, block id, marker, scheduled date, source, overdue, and
the two rendering roles `html` and `diagram`. The concrete list is `lognotes-qt/src/journal.rs`; QML binds
to it and parses no dates.

A placeholder row is why scrolling a year into the past cannot bloat the database: only a keystroke
materialises a day (`ensure_journal_page` + insert). This is a view-layer rule, not a schema one.

## Threading and delivery

The worker loop owns `Store` for its lifetime and receives `Job`s over a channel. It delivers results by
queueing a closure back onto the object's thread, so model resets and property changes only ever happen on
the GUI thread. Commands are thin translations to one core call, except `Submit` and the two
`*WithContent` commands, which exist so one user action is one undo step.

An empty `Run` is how `loadMore` asks for the next chunk; the bridge extends its date list by
`CHUNK_DAYS` and asks for a larger snapshot.

Building a snapshot is also where diagrams are drawn. The worker caches by the hash of each fence's code,
renders what it has not seen to `temp_dir()/lognotes-diagrams/<hash>.svg`, and puts the URL in the row.
The GUI thread never rasterises anything.

## View behaviour worth knowing

These are the traps that a unit test cannot see. The input path itself is covered by the livetest.

- **Ctrl+Z, Ctrl+K, and Ctrl+B are claimed in the delegate.** `TextEdit` binds them to its own per-widget
  undo, delete-to-end-of-line, and bold. A window `Shortcut` runs before the focused item but does not
  consume the key, so the delegate claims it first, flushes unsaved text, then calls the model.
- **There is no camelCase bridge.** `submit_block` is `submit_block` in QML. A unit test scans the QML for
  `journal.<name>(` calls and asserts each is a declared `#[qinvokable]`.
- **Every save resets the model**, which destroys the focused delegate. The model exposes a `revision`
  counter (the row count does not change on an edit), and the window restores `focusRow`/`focusCursor` on
  every revision. A `rebuilding` flag suppresses the focus-out save that would otherwise reset again and
  lose the caret.
- **A save waits for an input method to finish composing.** Saving replaces the editor holding the
  composition, and the composed character goes with it.
- **Closing flushes the pending edit.** The window keeps the unsaved text per row and calls `save_now` on
  close, which carries a completion channel so the close waits for the worker (bounded at 2 s).
- **A block has two views of one text.** At rest it is a read-only rich `TextEdit` over `html`; clicking
  enters edit mode at the caret translated back through `raw_position`; moving away renders again.
  `editingRow` lives on the window because every save rebuilds the delegates.
- **Enter continues a fence; elsewhere it splits.** `Shift+Enter` breaks a line anywhere. The slash menu's
  `Code block` starts a closed fence and leaves the caret on the body line, which is the path for a
  keyboard whose grave key is dead.
- **A slash opens the block's commands** only at the start of a word. Its state lives on the window, the
  popup takes no focus, and saving is held while it is open so the editor and caret rectangle survive.
- **A click on a link at rest follows it.** The rendered block resolves the link with the view's own hit
  test before deciding to edit. Ctrl+click does the same inside the editor, rescanning the editor's
  unsaved text.
- **Opening a page ensures it exists**, and the placeholder on a named page carries the page's name, not
  a date. `Materialize` and `Submit` carry a destination, day or page.
- **The agenda is spliced in by the bridge, not by the column.** An empty agenda contributes no rows, so
  there is no heading to hide. The agenda checkbox sets `DONE`; the block checkbox cycles.
- **Layout is anchored, not a `Row`.** An editor whose width is computed from its own x inside a Row is a
  binding loop, and Qt collapses the width to 0.
- **Qt 6.12 ships Controls' `Calendar` as a singleton**, so the date picker is built from `MonthGrid`,
  `DayOfWeekRow`, and `CalendarModel`, with a focusable content item.
- **The debounce is in QML** (250 ms); only structural keys flush immediately.
- **Focus is taken in the same event, not on the next frame.** A keystroke typed the instant a block is
  clicked has to land in it.
- **The list keeps no off-screen delegates** (`cacheBuffer: 0`), because a cached delegate from before a
  rebuild is findable and the livetest once clicked a stale star.
- **One palette, keyed by theme.** Every colour is a role on a `QtObject` computed from `root.darkTheme`;
  a third theme is another table, not a sweep. The window fades in with `opacity`, not `visible`.
- **Dialogs are skinned, not stock.** `ThemedDialog` carries the page surface and theme; the OS file
  pickers are the exception.
- **Links and code colours are inline**, from the same palette, because Qt's stock anchor blue and the
  control chrome belong to neither theme.

## Interaction rules

The user-facing rules for reaching a day, `[[link]]` completion, caret movement, folding, page
rename/delete, search, and the settings page are specified in `openspec/specs/` and driven by the livetest.
This document only records the implementation traps above.

## Settings, backups, and restore

A word in the bar opens the settings page over the column. It shows the database and backups paths, the
backup list, Back up now, restore, Import/Export, the note font, and the build and platform in About. The
policy lives in `lognotes-qt/src/backup.rs`: a daily copy, the newest seven kept, with separate counts for
manual, pre-migration, and pre-restore copies so one kind cannot evict another. A backup is written before
typing and a failed backup never refuses to open the notes.

Restore saves the live database as `pre-restore-<timestamp>.db`, stages the chosen file, opens it once to
prove it is a database, and only then swaps it in. Import is one transaction and one undo step; Merge is
idempotent and Replace-all clears every block first. `openspec/specs/note-storage/` and
`openspec/specs/markdown-portability/` are the contracts; `tests/export_import.rs` and `tests/backup.rs`
pin them.

## Agent bridge

`lognotes-mcp` talks to the running app over a loopback HTTP channel. The app is the only writer: the
bridge hands each request to the worker, which calls the same `Store` as every UI command. An agent write
is one composite undo step. The listener binds `127.0.0.1` on an ephemeral port after the store is ready
and writes `lognotes-agent.json` beside the database with the port, a per-launch token, and the pid; the
file is user-only and the token is never logged. A write is refused with `editor_busy` while a block
editor owns the caret.

The contract is `openspec/specs/agent-bridge/` and `openspec/specs/agent-tasks/`; the livetest covers the
round trip and the one undo.

## Failure and single instance

`start()` sets `error` and leaves `ready` false when the store refuses to open; QML shows the error pane
and hides the column. `ready` is the only gate on rendering rows, so a broken database can never look like
an empty journal.

`start` takes an exclusive lock on `<database>.lock` before opening the store, and the handle lives for
the process. A second launch says LogNotes is already running and opens no store, with `can_restore` false
so it cannot swap files under the first. The lock helper has a unit test; the two-window message is a
manual check.

## Diagnostics and packaging

`lognotes.log` sits beside the database, names the build, platform, and data path on its first line, and
records startup, migrations, backups, restores, imports and exports, agent consolidations, and panics. It
rotates at 1 MiB and keeps three files, and a log that cannot be written never stops the notes.

The release artifacts and their install steps are in `README.md`; packaging is `make dist` and
`packaging/windows.ps1`.

## Known limitations

- Markdown styling cannot invent glyphs: a list's `-` and a quote's `>` stay visible while editing. A
  diagram cannot be enlarged and is drawn in blocks only.
- Backspace at the start of a non-empty block does not merge it into the previous one; only an empty block
  is deleted. The composite merge is a recorded omission.
- Focus restoration is index-based; a keypress that changes the row count between snapshot and rebuild can
  land the caret one row off.
- `cursorPosition` is UTF-16 while core splits at UTF-8 byte boundaries; they agree for BMP text and
  diverge for emoji.
