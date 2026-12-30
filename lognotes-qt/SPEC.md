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
holds no note data of its own beyond the rows currently on screen, and it never constructs SQL.

It also draws what the text means, without ever rewriting it: a block at rest and a read-only row are
rendered from escaped HTML, a ```mermaid fence is drawn to an SVG the view loads, a block's images draw
under its line from cache files the worker materialises, and the editor itself is
plain text — styling is for reading, never for editing.

## Boundary

- **Depends on:** `lognotes-core`, `cxx-qt` / `cxx-qt-lib`, `chrono` for date arithmetic on chunks,
  `mermaid-rs-renderer` (default features off — the SVG path only) for fences, and Qt's SVG image plugin
  to draw them.
- **Forbidden:** `rusqlite` (the bridge must not own or reach a `Connection`), file-system writes of its
  own beyond the diagram and image caches, and any second writer thread.
- **Depended on by:** nothing. The crate's one binary is the application.

The C++ in this crate is hand-written shims beside the generated glue: `driver_shim.cpp` drives the
window under the `driver` feature, `window_shim.cpp` is the Windows frame, `webengine_shim.cpp` the board's
web view, and `clipboard_shim.cpp` reads the clipboard QML cannot reach — an image-only clipboard as PNG
bytes, empty for any other, which is what keeps a text paste exactly as it was. Everything else is cxx-qt's.

## QML file map

`main.qml` is the entry point and the only root object: the `ApplicationWindow`, one `Theme` instance, the
window state and functions, the shortcut table, the file and folder pickers, and the column's `ListView`.
Everything else is an uppercase component in the same `qml/` directory, registered beside `main.qml` in
`build.rs` with `QmlModule::qml_files`. The module URI and the `qrc:/qt/qml/com/lognotes/app/qml/main.qml`
entry point do not change, so the driver still grabs the one root window.

| File | Owns |
| --- | --- |
| `Theme.qml` | the one palette, keyed by `darkTheme` |
| `QuietButtonBase.qml`, `QuietFieldBase.qml`, `ThemedDialogBase.qml`, `WindowControlBase.qml` | the four leaf controls: the quiet button, the themed field, the themed dialog frame, and the Windows window glyphs |
| `SlashMenu.qml`, `LinkMenu.qml`, `PageMenu.qml`, `SearchPanel.qml` | the slash command popup, `[[`/`#` completion with `+N more`, the page actions menu, and the search results panel |
| `DatePopup.qml` | the calendar and the one date decision (schedule, insert, clear, open) |
| `DumpDialog.qml` | the dump preview, its line model and selection |
| `SettingsPage.qml` | Appearance, Data, Remote work, Backups, Move notes and About |
| `FontDialog.qml` | the font filter, model, preview and apply |
| `NewBoardDialog.qml`, `BlockPicker.qml`, `ImportModeChooser.qml` | board creation with its inline validation and copy, card add/relink search, and the import mode choice |
| `RenamePageDialog.qml`, `DeletePageDialog.qml`, `ConfirmRestore.qml`, `ConfirmReplace.qml`, `ShortcutsHelpDialog.qml` | the remaining in-app dialogs |
| `StatusOverlay.qml` | the unreadable-store pane and the two note lines |
| `TopBar.qml` | the wordmark, sidebar toggle, search field (with its debounce), and the Windows controls |
| `Sidebar.qml` | pinned destinations, Back/Forward, Favourites, Recent and the theme toggle |
| `PageHeader.qml` | the page title, star, page menu trigger and, on a board, Block + |
| `RemoteStrip.qml` | the quarter label, share, written-day counts, fact mini-bar and planned segment; clicking it opens the statistics page |
| `DayModeControl.qml` | the Remote switch for a day, shared by day headings and day pages |
| `RemoteStatsPage.qml` | the Remote work statistics page: fact hero, forecast, the quarter calendar, quarters table and cumulative total |
| `RemoteCalendar.qml` | the clickable quarter calendar: the echoed quarter's three months, its counts summary and legend, day toggles by click and keys, and one Tab station with date-held focus |
| `BoardView.qml` | the `WebEngineView`, its `WebChannel` bridge, the document/block/theme pushes and card opens |
| `BlockRow.qml` | one column row: heading, indentation and guides, fold, task box or bullet, scheduled chip, editor, rendered text, agenda/reference/result rows, the diagram, the image column, and the drop target |

The root owns the state that must survive a delegate rebuild or that several surfaces share: the theme
choice, note font and font families, `focusRow`/`focusCursor`/`wantsFocus`/`rebuilding`/`focusRetries`,
`dayModeFocusDate`/`dayModeFocusPending`, `editingRow`, `focusTerm`/`pendingTerm`, the unsaved map, the
slash and link menus' state, search state, the
sidebar collections, the history stacks, the settings and pending import/export/restore values, the dump
state, and the one-turn shortcut claim. Every window-level `Shortcut` stays on the root, because it sees keys
outside a focused editor.

A component receives `host` (the window), `theme` (the palette) and, when it talks to the model, `journal`.
It owns its own visual tree, local ids, local models and local working state; it never reaches into a sibling
component's ids. The leaf controls keep a one-line inline adapter in `main.qml` so their call sites pass the
root's host and palette without repeating them.

`BlockRow.qml` exposes exactly the surface the root reads: `blockEditor` (the editor `TextEdit`), `isBlock`,
`isHeading`, `isAgenda`, `isReference`, `isResultPage`, `rowDepth`, `rowBlockId`, `rowDate`, `rowText`,
`rowDayMode`, `rowWritten`, `rowFoldable`, `rowCollapsed`, `rowPlaceholder`, and `stopPendingSave()`. The root does not
depend on any other id inside the delegate. The per-row debounce, the editing/rendered switch, the fold,
task box, scheduled chip, agenda check, reference source label, result row and diagram all live in the
delegate.

The store is opened *inside* the worker thread, from a path `main` publishes before the window loads, so
the GUI thread never has an open handle to pass around — or to leak into a delegate.

## Model rows

`rowCount`/`data` expose one flat list, rebuilt wholesale from a snapshot. A row is one of a few kinds,
carried in the `kind` role:

| kind | meaning |
| --- | --- |
| `heading` | A journal date. Carries `date`; the QML formats it for display. |
| `block` | A persisted block, carrying `blockId` and `depth`. |
| `placeholder` | The block an untouched day shows so the cursor has somewhere to land. `blockId` is `-1` and **nothing is written** until the first keystroke. |
| `agenda-header` | The `Scheduled` heading, present only when something is due. |
| `agenda-row` | A due block, spliced directly under today's blocks; carries the same `blockId`, so acting on it acts on the block. |
| `page-header` | The name of the page being viewed. Carries `date` when that page *is* a journal day — a date is a name a block can link to — so the header renders as a day and the star stays hidden. |
| `reference-header` / `reference-row` | `Linked References` and the blocks that link this page. |
| `unlinked-header` / `unlinked-row` | The collapsed `Unlinked mentions (N)` group and its rows. |

Roles are `kind`, `text`, `depth`, `date`, `blockId`, `placeholder`, `marker`, `scheduled`, `source`,
`overdue`, `html`, `diagram`, `diagramError`, `images`, `foldable`, `children`, `dayMode`, `written`.
`images` is a block's pictures as a JSON array — `alt`, `file://` `source`, pixel `width`/`height`, and
`stored` — empty on every other kind; agenda, reference, and search rows and board cards show the alt in
brackets in their HTML instead, and draw no picture. `date` is a journal date, or
the day a linked date named when the row is a `page-header`; either way it stays ISO `YYYY-MM-DD` in the model
and is formatted in QML — the core never learns a locale, and the view never parses a date. `overdue` is the
one shared rule — an open task whose scheduled date is before today — on both a block row and an agenda
row, and is never true for a done task. `dayMode` is the
day's stored mode (`""`, `"remote"`, or `"office"`), set on a day heading, its blocks, and a day's
`page-header`; `written` says the day has a block with text, which the keyboard cycle's announcement needs
and the screen alone cannot always show.

Four more properties belong to the shell rather than to a row: `theme` (the active theme's effective
id — a custom theme's id, or "light" when the stored id does not resolve), `themes` (every theme the
bridge resolved, in picker order — Light, Dark, the custom themes, then the eight fancy built-ins
alphabetical — as JSON with each theme's resolved tokens, `isDark`, density and factor, font token,
and stored overrides — the palette's single source, computed on the worker), `font_family` (the
*effective* note font's family: the active custom theme's token when it has one, otherwise the legacy
setting, which a fancy built-in's activation has just written its preset family into; empty for the
app default), `sidebar` (the two lists as
`{"favourites": […], "recent": […]}`), and `page_favourite` (whether the page in view is starred).
Five more belong to remote work: `remote_current` (the current quarter's fact as
`{"label":"Q4 2026","year":2026,"quarter":4,"remote":3,"office":2,"written":5,"percent":"60.00"}`,
with `percent` null when nothing was written), `remote_history` (the same objects for every quarter with
written days, newest first), `remote_forecast` (the current quarter's known-day forecast: known remote and
office, planned remote and office, remaining calendar days, and its percent over known), `remote_calendar` (the shown quarter's calendar as one atomic
payload — `offset`, `today`, `year`, `quarter`, `counts` (`writtenRemote`, `writtenOffice`,
`plannedRemote`, `plannedOffice`, `unmarkedFuture`), and `days` of `{date, mode, effective, written}`
with `mode` the saved mode or null and `effective` core's), `remote_totals` (the cumulative fact over every quarter), and
`page_day_mode` (the day page in view's mode: `""`, `"remote"`, or `"office"`). All of it is computed by core
queries on the worker per snapshot; QML formats dates and percentages, it never assembles the sets.

Two more belong to the quick switcher: `hits` is the last search answer as
`{"error": "…", "query": "…", "total": 0, "hits": […]}` (its own change signal is what rebuilds the list,
so no counter is needed), and `focus_row` is the row a search hit asked the caret to go to, -1 when none.
`query` is the exact dispatched query the answer belongs to.

`board` is the board's Excalidraw document as text, empty outside a board. `board_blocks` is the map the
canvas needs to draw its cards, keyed by block id: each entry has `blockId`, `html`, `marker`, `scheduled`,
`source`, `date`, `missing`, `diagram`, and `diagramError`. `board_pick` is a pending block-picker request
as `{"mode":"add"|"relink","elementId":"…"}`, else empty.

Three of those roles carry rendering rather than data: `html` is a read-only row's text already rendered
from the same scan the editor styles with (marks dropped, links carrying `page:` or a URL, an image
reference omitted from a block's own line and bracketed as `[alt]` on a summary row), `diagram`
is the `file://` URL of the SVG drawn for that block's fence, with `diagramError` holding one line when
the fence did not parse, and `images` is the column of pictures under the block.

Placeholder rows are why scrolling a year into the past cannot bloat the database: only a keystroke
materialises a day (`ensure_journal_page` + insert). This is a view-layer rule, not a schema one.

## Three views

The model shows the journal column, one page, or a board's canvas — a named page, a board, or a journal day
reached by its date. `open_page(name)` / `show_journal()` set the mode, which is carried to the worker with
every job so each snapshot is built for the view that asked for it: a page snapshot is its blocks plus
`references(page)`, and for a date that page is the journal day itself; a journal snapshot is days plus the
agenda. `Mode` keeps `Journal`, `Page(name)` and `Search(query)` only. The canvas routing lives in the
`Mode::Page` snapshot: the worker reads the page's board row and returns the canvas view when it has one,
the outline otherwise. `journal.view` still reports `"board"` for a canvas page, so QML keeps working.
`open_page` is the one open path, used by Favourites, Recent, Ctrl+K results and `[[links]]`; opening never
creates a board and never converts either type. `create_board` is the only creator and persists
`Mode::Page(name)`. There is no view switch: a board never shows blocks, and a page never shows the canvas.
So a day has two views — where it sits in the column, and its own page — and only the column carries the
agenda.

The page names ride along with each snapshot as a JSON array (`page_names`) for the dump context, and
`board_names` rides beside it as the board pages' names for the New board dialog and the type mark. Link
completion does not ride on `page_names`: QML asks the worker per keystroke and paints the ranked answer
core returns in `completion`. Switching views replaces every row, so QML sets `pendingViewFocus` and puts the
caret in the new view's first block once its snapshot lands — without that, the caret is nowhere and typing
after a switch goes into the void. A board snapshot replaces the row list with zero rows and a new `board`
value; `BoardView.qml` loads it into the embedded Excalidraw view.

## The board canvas

The board is Excalidraw in a `WebEngineView`, not a native canvas. The bundle is local and offline: Vite
builds one classic script into `web/dist`, with Excalidraw, React, the block card, `qwebchannel.js`, fonts,
and the asset path. The view loads it from a `file://` URL resolved by `board_web_url()`: a packaged `web/`
folder beside the executable, or `web/dist` in the source tree; `LOGNOTES_WEB` overrides both. Remote
content is refused by the page settings.

`WebChannel` registers the `Journal` object as `bridge`, which is the only data path. JavaScript calls
`saveDocument(json)` (a debounced `Job::SaveDocument`, outside app undo), `blocks(idsJson)` (a `Job::Blocks`
answer pushed back as `board_blocks`), `openBlock(blockId, page, date)` (the same path as a search hit), and
`pickBlock(elementId)` (asks QML to relink a missing card). QML pushes `lognotesInit(document, theme)` once
the page loads, then `lognotesLoad(document)` on a document change, `lognotesBlocks(json)` when the worker
answers, `lognotesTheme(theme)` when the theme changes, and `lognotesAddBlock(id)` / `lognotesRelink(id,
elementId)` from the block picker. The theme on the wire is an object — the resolved `palette` plus
`isDark` — not an id: new block cards take stroke and background from the palette (saved elements keep
their colours), and only the Excalidraw light/dark enum comes from `isDark`. Density never reaches
the board in v1; cards stay 280×180.

A block card is an `embeddable` element with `link = lognotes://block/<id>` and `customData.blockId`. Its
body is the app's already-escaped HTML with `pointer-events: none`; the card's own click opens the block. The
canvas owns its undo: Excalidraw's `Ctrl+Z` never crosses into the app's history. The board document is a
plain debounced write, not an app undo step; deleting the page captures the document, so one app undo
restores the page and its canvas.

The New board dialog creates a board; `Block +` opens the native block picker, which searches with the
same `search` query the switcher uses, then asks the canvas to add a card at the viewport center. The same
picker is opened in relink mode by a missing card.

The New board dialog validates before it writes. An empty name, a name with brackets or a line break, a
date, and a name that is already a page each put a short message under the field and leave the dialog
open; the name of an existing board opens that board and closes the dialog; a fresh name calls
`create_board`. Its copy reads "A board is a canvas. Its cards point at blocks that live on pages and
days." A board row shows a small `▦` after its name in Favourites, Recent and Ctrl+K page hits, while a
page row shows none; the glyph is decoration and the row's accessible name ends in `, board`. The live test opens a board, adds a card, edits the block on its
page, clicks the card, draws an arrow, deletes the block, sees `Missing block`, undoes, exports, imports, and
screenshots light and dark.

## Threading and delivery

The worker loop owns `Store` for its lifetime and receives `Job`s over a channel: `Start` (open, or
re-open after an error), `Run` (an optional command, then a fresh snapshot of the loaded dates), and
`Flush` (a command plus a completion signal, for writes that must land before the process exits). It
delivers results by queueing a closure back onto the object's thread, so model resets and property
changes only ever happen on the GUI thread. Commands are `Update`, `Materialize`, `Submit`, `Indent`, `Outdent`, `Delete`, `Undo`, `Redo`, `SetDayMode`, and the
board's `BoardCreate` — each a thin translation to exactly one core call. The canvas document does not use
the command path: `Job::SaveDocument` writes it without a snapshot, because the canvas already shows it, and
`Job::Blocks` answers the card map without rebuilding the column. `Submit`, `SetMarkerWithContent`,
`SetScheduledWithContent`, `IndentWithContent`, and `OutdentWithContent` are single commands so one `Ctrl+Z` takes a whole user action back. `SetDayMode`
writes outside app undo but still answers with a fresh snapshot, so the heading and the summary update.
`ShiftRemoteCalendar` and `ResetRemoteCalendar` write nothing to the store: the worker loop owns
`current_remote_calendar_offset` beside `current_mode`/`current_dates`, applies only those two
commands to it (clamped to core's bound), and builds every snapshot's `remote_calendar` from it — so
the offset survives between snapshots and a day-mode change never returns the calendar to today's
quarter by accident. QML emits a shift or reset only once `journal.ready` (the calendar's navigation
handlers and `openRemoteStats` guard, the M3 rule): a dispatch before the first snapshot would be
dropped with empty dates, and defining the no-op at the call site keeps it from reading as a lost
navigation — every surface that opens the statistics page is itself shown only when ready.

An empty `Run` (no command) is how `loadMore` asks for the next chunk: the bridge extends its own date
list by `CHUNK_DAYS` (14) and asks for a snapshot of the larger window.

Building a snapshot is also where diagrams are drawn and images materialised. The worker keeps a cache
keyed by the hash of each fence's code, renders what it has not seen to
`temp_dir()/lognotes-diagrams/<hash>.svg`, and puts the URL in the row — so a snapshot never redraws an
unchanged diagram, and the GUI thread never rasterises anything. That cache lives in the OS temp
directory because it is derived data: losing it costs a redraw. A block's images are materialised the
same way from their BLOBs, with one deliberate difference: the cache is `cache/assets/` under the app
data directory, beside the database, because work screenshots are not derived data to scatter in temp.
It is still derived — deleting it costs a re-materialisation — and is bounded to about 200 MB
(`CACHE_CAP_BYTES`). On startup, after the store sweeps orphaned assets and before the first snapshot,
the worker removes cache files whose asset is gone, then a size pass removes files oldest-modified first
until the cache fits. The same size pass runs after a snapshot materialised a new file, keeping files
referenced by the visible preview or a pending snapshot payload so an unlinked file never vanishes under
a reader; only files whose asset is still stored are candidates, so every removed file regenerates on
demand. Removal is best effort (Windows may refuse a file still in use) and the orphan sweep's behaviour
is unchanged.

## View behaviour worth knowing

- **An image arrives three ways, one command.** `Ctrl+V` with an image-only clipboard (the delegate
  claims the press only when the bridge answers the clipboard held one; a text or image-plus-text
  clipboard pastes the text as always), a drop of files on a block (appended in drop order; a heading or
  empty space has no drop target, so nothing is invented), and `/Image` with a file picker (the token
  waits like the date dialog's, and cancelling or a refusal writes it back as ordinary text). Each
  carries the editor's live text, so unsaved typing and the token's removal land in the same undo step
  as the image; a placeholder materialises carrying it. Files are asked about before dispatch
  (`image_file_refusal`) so a refusal never costs the typing, and validated again by the core when the
  worker reads them; every refusal is one quiet line on the note surface naming its file. Alt text
  defaults to the file name, or a dated "Pasted image" for paste. The pictures draw in a column under
  the row, sibling to the diagram area: column-width and 420-DIP caps, the aspect box reserved from the
  stored pixel size, visible while editing, a missing image as one quiet note in the diagram-error
  shape, and each picture one accessible element named by its alt, outside the Tab chain. `/image` is in
  the shortcuts help.
- **Ctrl+Z has to be handled in the delegate.** `TextEdit` swallows it for its own per-widget undo, which
  knows nothing about block creation, indentation, or other days, so the delegate's `Keys` handler claims
  it first, flushes any unsaved text, then calls the model's undo/redo. The window-level `Shortcut`s only
  cover the case where focus sits outside a block.
- **cxx-qt does not camelCase Rust identifiers for QML.** `submit_block` is `submit_block` in QML, not
  `submitBlock`. A mismatch compiles and fails only when the key is pressed, so a unit test scans the
  QML for `journal.<name>(` calls and asserts each is a declared `#[qinvokable]`.
- **The agenda is spliced in by the bridge, not by the column.** `apply` inserts the agenda rows after the
  first day's blocks when building the row list, which is what places them "right under today" without the
  list having to know what an agenda is. An empty agenda contributes no rows at all, so there is no heading
  to hide.
- **A task's box toggles done; a plain block has no box.** The box on an open task marks it done and the
  box on a done task reopens it, on a block row and an agenda row alike; a plain block draws only its
  bullet, hover and editing included. No TODO/DOING/DONE badge is drawn beside the box.
- **A block's bullet is always drawn for a plain block.** A task's box occupies the same 14-DIP gutter
  slot as the bullet, so the text starts at the same x in every state; the 24-DIP hit target is on task
  boxes only, and a press on the text still edits.
- **`Ctrl+Enter` makes a task, closes an open task, or reopens a done one.** It never returns a task to
  plain; `/Remove task` is the route back, clearing its date in the same undo step. Slash `Task` and
  `Done` set the other states.
- **Layout is anchored, not a `Row`.** An editor whose `width` is computed from its own `x` inside a `Row`
  is a binding loop, and Qt resolves it by collapsing the width to 0 — which looks exactly like "clicking
  a block does nothing".
- **Qt 6.12 ships Controls' `Calendar` as a singleton**, so it cannot be instantiated at all
  ("Composite Singleton Type Calendar is not creatable"). The date picker is built from `MonthGrid` +
  `DayOfWeekRow` + `CalendarModel`, with a focusable content item so `Enter`/`Esc`/arrow keys work.
- **The debounce is in QML** (250 ms), because the timer is a view concern and Qt already has one. Only
  structural keys — Enter, Tab, Shift+Tab, Backspace on an empty block — flush immediately.
- **Every save resets the model**, which destroys the focused delegate. Two things follow, and both are
  load-bearing: the model exposes a `revision` counter bumped on each applied snapshot (the row count does
  not change when a block is merely edited, so `countChanged` cannot be the trigger), and the window keeps
  `focusRow`/`focusCursor` and restores them on every revision.
- **A blur caused by that rebuild must not save again.** The delegate's focus-out handler would otherwise
  queue an edit, whose snapshot resets the model once more — and since the row count is unchanged the
  second time, no restore fires and the caret is simply gone. A `rebuilding` flag, set when any command is
  dispatched and cleared when its snapshot arrives, suppresses exactly that save.
- **Backspace on an empty block deletes; on a day's first block it simply does nothing** beyond clearing
  text, because the core refuses to merge across pages.
- **Closing flushes the pending edit.** Typing is debounced, so closing the window would otherwise drop
  whatever was typed in the last 250 ms. The window keeps the unsaved text per row and, on close, calls
  `save_now` for each: that job carries a completion channel, so the close waits for the worker to commit
  (bounded at 2 s) instead of racing the process exit.
- **A block has two views of one text.** At rest it is a read-only rich `TextEdit` over the `html` role —
  the markdown rendered, marks gone — and the plain editor is hidden. Clicking the rendered text
  enters edit mode at the caret the click landed on, translated back into the raw text by `raw_position`
  (the rendered text is shorter than the raw one, so the two offsets are not the same number). Moving the
  caret away renders the block again. `editingRow` lives on the window, not on a delegate, because every
  save rebuilds the delegates and the open block has to stay open across that.
- **An empty block is always the editor**, since there is nothing rendered to click.
- **A click on a link at rest follows it.** The rendered block resolves the link with the view's own hit
  test (`linkAt`) before deciding to edit, because a `TapHandler` takes the press and the read-only view
  therefore never gets to emit `linkActivated`; the pointer turns into a hand over a link. `Ctrl+click` in
  the editor is unchanged.
- **Opening a page ensures it exists.** `open_page` dispatches `EnsurePage` before the snapshot, so a link
  naming a page nothing has written yet lands on an empty page you can type in. That needed a second fix:
  the placeholder row on a named page carries the page's *name* in its `date` field, and materialising it as
  a journal day failed — `Materialize` and `Submit` now carry a destination, day or page, chosen from the
  view's mode.
- **Ctrl+K is a window shortcut, claimed in the delegate.** `TextEdit` binds it to delete-to-end-of-line,
  so the delegate's key handler takes the key; the window-level `Shortcut` (`WindowShortcut`) calling
  `focusSearch()` covers everywhere outside a block. Which of the two sees a press inside a block
  first is not reliable (and the shortcut is not delivered at all while the window is inactive), so
  both claim the press through `claimShortcutAction()` — one action per press, in either order. The
  same split covers `Ctrl+B`, `Ctrl+Shift+S`, and `Ctrl+Shift+R`.
- **Focus is taken in the same event, not on the next frame.** A keystroke typed the instant a block is
  clicked has to land in it, and a frame's delay silently eats it — this is what made starting a fence
  feel broken. `beginEdit` and the caret restore after a rebuild both call the focus path directly and
  fall back to a deferred attempt only when the row's delegate is not instantiated yet. A keystroke typed
  inside the round trip of a split — before the new block exists — is still dropped; at human typing speed
  the split has landed.
- **A save waits for an input method to finish composing.** While `inputMethodComposing` is true the
  debounced save is held back and restarted when it clears, because saving rebuilds the model, the rebuild
  replaces the editor holding the composition, and the composed character goes with it. This one is stated
  from the mechanism rather than from a test: Qt Quick ignores a synthesised input-method event, so the
  harness cannot exercise the path — a dead key on the Spanish layout, which is what ` is there, is the
  case it exists for.
- **Editing is plain text.** The editor is a bare `TextEdit`: no character formats, no syntax
  highlighter, nothing styled — every character the same weight, colour and size, marks showing as
  themselves. Styling belongs to the rendered view only, which is why nothing in the editor can fight the
  caret or the undo stack. This started as a highlighter that dimmed the marks while typing; it was
  removed, and with it the hand-written C++ shim and the format buffer that fed it.
- **Enter continues a fence; elsewhere it splits the block.** With the caret inside an open fence — on the
  line that opened it or in its body — Enter adds a line to the block, so typing ``` is all it takes to
  start a code block; on the closing line, or outside any fence, Enter splits into a new block as before.
  `Shift+Enter` still breaks a line anywhere, which is how the first line of a fence is started. `END` on a
  multi-line block stops at the end of the line, so anything that means "the end of the block" uses
  `Ctrl+End`. The slash menu's `Code block` starts the same fence without typing a backtick: on a keyboard
  whose grave key is dead, three presses give two backticks and never open it.
- **A slash opens the block's commands.** Typing `/` where it begins a word — start of the block or after
a space, so `and/or` and a URL never trigger it — opens a menu beside the caret that filters as you type:
`Task`/`Done`/`Remove task`, `Scheduled`/`Clear date`, `Today`/`Tomorrow`/`Pick a date`,
`Code block`, `Time`, `Fold/Unfold block`, `Delete block`, `Indent block`, `Outdent block`.
`Fold/Unfold block` is one static entry matched by fold/unfold/collapse/expand; it reuses
`toggleFold()`, so folding stays outside undo and only the token's removal is an edit. `Delete
block` refuses on the day placeholder (keeping the typed text and answering in the note line, the
way `Esc` keeps a token) and lands the caret on the previous or next editable block past the
deleted subtree. `Indent block`/`Outdent block` strip the token and move the level through
`indent_with_content`/`outdent_with_content`, one undo step for both halves like the task and
schedule below.
`Up`/`Down` move, `Enter` or a click runs one, `Esc` leaves the token as typed. Picking replaces the token
with the command's effect, and each command is one undo step.
`Code block` is the one command that writes markdown: it puts a closed fence on lines of its own and leaves
the caret on the empty body line, because a fence is the only way the block can be code.

  Three things make it hold together. Its state lives on the window, not on a delegate, because every save
  rebuilds the delegates; the popup takes no focus (`focus: false`) so keystrokes keep arriving in the
  editor, whose key handler claims the navigation keys before their old meanings; and **saving is held for
  as long as it is open** — the debounce does not restart — so the editor, and the caret rectangle the menu
  hangs from, survives the menu's lifetime. Every exit writes what was typed: leaving the token resumes the
  debounce, a page switch or another block runs an immediate write, and a dismissed token stays as text.
  The token scan is in QML on purpose: `cursorPosition` and JS strings are both UTF-16, while core's offsets
  are bytes, so scanning there avoids the conversion the raw/rendered caret already has to fight.
- **A day page's header reads as a day.** A journal day opened by name (a `[[2025-11-02]]` link, or a date
  hit in the switcher) is just a page row, so the page branch of the snapshot serves it unchanged — but its
  header carries the day in the `date` role, which renders the column's own "Monday, November 2, 2026" and
  hides the favourite star. No agenda there: the agenda belongs to today's place in the column, and a day
  page shows the day's blocks and references only.
- **The date picker has two purposes, one write.** `Ctrl+Shift+S` opens it to set a block's scheduled date;
  the slash menu opens it to write the picked day into the text as a link, or (via `Scheduled`) to do the
  former while also eating the token. The second case keeps the pending token on the window and defers the
  text edit to *accept*, so the date and the rewritten text land as one command; `Cancel`/`Esc` writes the
  token as it was typed, and `Clear` clears the date through the same composite. The dialog is opened on the
  next turn (`Qt.callLater`) because a popup opened while the menu's overlay is still closing gets the focus
  but not the keys.
- **A link in an editor needs Ctrl.** Blocks are always in edit mode, so a plain click has to keep meaning
  "put the caret here". Ctrl+click resolves the character under the pointer through `link_at`, which
  rescans the *editor's* text rather than the stored one, so an unsaved link is clickable too. One
  function, `openLink`, decides what a `page:` href or a URL does, for the editor and for read-only rows
  alike.
- **One palette, resolved by the bridge.** Every colour in the window is a role on a `QtObject`
  (`page`, `panel`, `rule`, `border`, `text`, muted and faint text, `hover`, `accent`, `danger`,
  `success`, `warning`, `markerIdle`, `scrim`, plus `highlight` and the four `code*` tokens), bound to
  the active entry of `journal.themes` — QML hardcodes no hex. Light and Dark keep the colours they had
  before custom themes (Comfortable density, factor 1), so they render pixel-identical; the eight fancy
  built-ins are Comfortable too, each with a preset note font that activation writes to the legacy
  `font_family` setting (never a token on the built-in, so the picker can change it afterwards). A
  custom theme's base may be any of the ten built-in ids: it is its base's table — the one
  `builtin_tokens(id)` table, Light for an unknown id — with overrides applied, resolved on the worker.
  `isDark` is the `page` token's
  luminance, computed in the bridge. Every `pixelSize`, padding, spacing, and radius in `main.qml` goes
  through that factor (`root.scaled` / `root.dvalue`), multiplied constants only. The theme is read
  from the store, so the window fades in once the first snapshot arrives — `opacity`, not `visible`:
  a window hidden and then shown gets tiled by the compositor, which changes every layout assumption
  in the app. Window opacity is a QPA capability, so the fade is set only where the plugin implements
  it (`xcb`, `windows`, `cocoa`); Wayland has no protocol for it and offscreen/minimal have none, so
  there the window is opaque from the start rather than printing a warning on every reveal. The
  built-in palette is seeded into the model at `start`, so the error pane never draws with the
  transparent fallback.
- **The bar and the sidebar are the shell.** The top bar holds the wordmark, sidebar toggle, and search;
  Windows also has its window controls. The sidebar pins Journal, Back, Forward, New board, Go to date,
  and Settings above the scrolling Favourites and Recent collections, with the theme control pinned at the
  foot: it names the active theme with a sun/moon icon derived from `isDark` and opens the anchored theme
  picker. `Ctrl+Shift+T` in a block editor opens the same picker. Typing in the search field opens results
  below it, and `Ctrl+K` focuses it. Named pages share a fixed header with the title, star, and page menu;
  on a board it also carries Block +, with no view switch. Journal days keep their in-column date headings
  and their Remote switch.
- **On Windows the app draws the frame the OS would have drawn.** The window sets `Qt.ExpandedClientAreaHint
  | Qt.NoTitleBarBackgroundHint | Qt.CustomizeWindowHint | Qt.WindowSystemMenuHint`, so the client area
  covers the title bar while DWM keeps the shadow, the rounded corners, the resize borders, and the drag,
  double-click and system-menu hit tests. `CustomizeWindowHint` is load-bearing: without it Qt adds the
  default title hints back and paints its own caption over ours. The expanded-client-area flag also makes
  Qt report the title bar height as a safe-area margin, and since 6.9 an `ApplicationWindow` insets its
  content by it; the window sets `topPadding: 0` so the bar starts at the top edge instead of leaving a
  strip of window colour above itself. The bar is then the title bar, and minimize,
  maximize and close are QML rectangles in the theme palette, because Qt's title-bar overlay would draw
  system-coloured buttons in the top 31 DIP of a bar coloured from the app's own theme. The one affordance
  given up is the Snap Layouts flyout on hover; Win+Z still opens it. Linux keeps its own frame and no flag
  changes there, and the Windows shim restores the system-menu entries Qt greys out and the DWM dark border.
- **The preview is a preview, and the field can hand over to a full view.** The results panel is an item
  anchored under the search field — not a `Popup`, whose position in the overlay is computed by hand and
  which put itself outside the window when the numbers disagreed — clipped and sized to the space below the
  bar. It lists five pages and twenty blocks; when there are more, its last row reads "All results (N)" and
  `Ctrl+Enter` opens the same thing from the field. That view is a *mode*, like a page: every match as column
  rows, Pages then Blocks, each block with what matched picked out behind it, and `Esc` returns to the
  journal.
- **A search term belongs to the hit that carried it.** It is captured when a hit is activated and
  consumed by the block that hit names; every other navigation forgets it. Left behind, it moved the
  caret to where that word happened to sit in a *later* block — which is how a reference click put the
  caret inside a link and renamed the page it pointed at.
- **Focus leaves a block only when something else takes it.** The blur that follows a rebuild cannot say
  whether the caret is gone or merely being handed back, so `rebuilding` stays up until the next turn
  (`Qt.callLater`) and the delegate that was destroyed reports its blur while the flag is still set.
  The search field hands focus back when a hit is activated — leaving it there meant the next keystroke
  landed in the search box instead of the page that had just opened.
- **`Ctrl+K`, `Ctrl+B`, `Ctrl+Shift+S`, `Ctrl+Shift+R`, `Alt+Left`, and `Alt+Right` are window
  shortcuts, with claiming delegates.** A window `Shortcut` does not consume the key for the focused item,
  and `TextEdit` binds `Ctrl+K` to delete-to-end-of-line, `Ctrl+B` to bold, and `Alt+Left`/`Alt+Right` to
  word movement — so delegate and shortcut acting both would fire twice, and neither acting would let the
  editor eat the key. Both therefore go through `claimShortcutAction()`, a one-turn flag cleared on the
  next frame: the first to see the press acts (one toggle, one picker, one Back, never bold — bold is
  typed `**` text — and never a deleted line or a moved word), the second stands down. While a modal
  dialog is open the shortcuts stand down (`modalDialogOpen()`), so they never act behind a dialog; Back
  and Forward also stand down while Settings or the shortcuts help is open. The board canvas is the
  remaining gap: with keyboard focus inside the embedded `WebEngineView`, its web content may take the
  key before QML sees it, which no window shortcut can reach without changing the board.
- **The column keeps a session history.** Back and forward stacks of destinations live in the window,
  never in the store, settings, or app undo, so a restart starts empty. An entry names the destination
  (journal, a page — in its outline or on its canvas — a day page, full search results with their query)
  and stores the caret's block id, the editor offset, and the journal's loaded days and first visible row;
  each stack holds 50. Only a change to a different destination pushes and clears Forward: links, the
  sidebar, the search field, the date picker, a board card, the full-results step, and Esc out of the full
  results. Editing, folding, the theme, the sidebar toggle, Settings, and the help do not push. A page and
  its canvas are one destination named by the page, so opening the same name does not push a second entry.
  Back and Forward scan the stack for the first entry whose page still exists; a page deleted since its
  visit is skipped and never reopened or recreated, and when none remains the journal returns with its
  loaded days. A restore calls `show_page`, which records no visit, so Recent order changes only when a
  page is opened through a click, a link, Ctrl+K, Favourites or another normal `open_page` route. Leaving
  flushes the pending editor text, and leaving a board drains the canvas through the same
  `lognotesFlush`/250 ms path closing uses.
  On return the block id resolves in the new snapshot and takes the caret at its offset; a block that is
  gone or folded away falls back to the first editable block in the same view. Full search results reopen
  their query without inventing a caret. The board card's `openBlock` is published as a view request
  (`board_open`) so QML, where the stacks live, can record the board before opening the card's block.
  Mouse X1/X2 are left out: QML has no window-level mouse filter that would not compete with the canvas
  for every press.
- **The list keeps no off-screen delegates.** `cacheBuffer: 0` on the column, because every save rebuilds
  the model and a cached delegate from before the rebuild lingers in the tree — invisible on screen,
  but findable by anything that walks it, which is how the live test first clicked a stale star.
- **The column reserves its scrollbar's lane.** The vertical scrollbar overlays the list's right edge,
  over the delegates, and a press in its strip never reaches the row under it — which covered the Remote
  switch's right end, where the thumb rests while on, and made that end hard to press. A delegate's
  width is therefore the list's width minus the scrollbar's implicit width, so no row content goes
  under it.
- **A Remote switch press flips on the press, and the column rests while it is held.** Activating on
  release lost the flip whenever a hand drifted a few DIP during the click: at the track's right end
  the release landed past the switch, in the scrollbar lane (measured on Windows: 3 DIP rightward
  already misses, while a press-and-release at one point always lands). The write's snapshot also
  rebuilds the delegate under the still-held button, and the moves that followed it were taken by
  the scrollbar, jumping the column by ~100 DIP. The switch therefore activates on the press, as the
  remote-work spec's press rule says, and for 350 ms after a press the column is non-interactive and
  its scrollbar disabled — state held on the window, because the delegate that pressed is rebuilt
  away before the press ends.
- **Search is one overlay over the whole graph.** `Ctrl+K` opens a modal with one field; typing asks core
  (120 ms after the last keystroke) and the answer lands in `hits`, which QML turns into a `ListModel` of
  page hits and then block hits, each with where it lives — `today`, a date, or a page name. QML prepends
  at most one leading page-kind hit: a strict date with no written-day hit reads `Go to “YYYY-MM-DD”`,
  and a fresh valid name with no hits reads `Create page “X”`; neither is offered for brackets or a line
  break, and a matching hit suppresses the create row. The answer echoes the dispatched query (`query`),
  and QML adds a leading row only while that answer's query matches the trimmed field; typing another
  character removes the stale row until the new answer arrives. Both rows are kind `"page"`, so the group
  label, the trailing `page`, the board-mark check and `searchActivate` need no special case. `Up`/`Down`
  and `Enter` drive it, `Esc` closes it. Opening a block hit asks for its page or day and for the caret to
  go to `focus_row`; the caret is then put on the match by looking for the query in that row's text, since
  core returns where the block is, not where in the block the words are.
- **One button style, one popup palette.** `QuietButton` is the window's only button: an outlined control in
  the page's own colours. `main` forces the Quick Controls style to `Basic` before the application object
  exists, because `QuietButton` customizes `background` and `contentItem` and a native style (Windows)
  rejects both, warning once per button and leaving the control undrawn as designed. The date picker and
  the completion menus are cream panels with a hairline border
  and a tinted hover row, because the control style's default chrome is dark and the text drawn on it was
  `#242424` on `#2a2a2a` — a menu you could not read.
- **Dialogs are skinned, not stock.** Every in-app modal dialog — rename, delete, import
  mode, restore, and export — uses `ThemedDialog`: the page surface, a hairline border, a themed title,
  and a themed modal overlay, with `QuietField` for its text inputs. A stock `Dialog` takes its panel and
  header from the system palette, which is not the app's own light/dark theme: with a light app theme on
  a dark desktop the panel and the dark-on-light labels collided, and the stock chrome read as another
  application. The OS file and folder pickers are the exception; their appearance belongs to the platform.
- **Links carry the theme's accent, inline.** Qt draws an anchor in the palette's stock link blue, which
  belongs to neither theme — harsh on a dark page, foreign on a cream one. Every rendered anchor therefore
  carries `style="color:…"` from the same palette as the fences, and keeps its underline as the affordance.
- **Code fences are coloured by the resolved palette.** The bridge builds its render colours from the
  active theme's tokens (link and keyword from the accent side, string, comment, number, and highlight
  from their own tokens) and hands them to `to_html_block`; core decides what a token is, the palette
  decides what it looks like. Diagrams take `page`/`text`/`textFaint` the same way, and their cache key
  hashes the whole palette fingerprint plus the fence code. A fence whose language nobody knows renders
  as plain code.
- **A backup is written as the store opens.** The worker copies the database with SQLite's own `VACUUM
  INTO` (a consistent copy of a live file, not a read of its pages) into `backups/` beside it, at most once a
  day. Daily copies cover thirty days: the seven newest are kept individually as `daily`, and of the older
  ones the newest copy of each of the preceding three ISO weeks is kept as that week's `weekly`
  representative (ISO week buckets, so a missed day never leaves a hole). Then a folder ceiling of about
  4 GB removes the oldest daily and weekly copies one at a time until the folder fits, never the newest
  daily copy; the total counts every regular file in the folder, including leftover temporary files.
  Manual, pre-migration and pre-restore copies are protected from the ceiling and keep only their own
  count limits (seven manual, three of each safety kind), so one kind cannot evict another. A removal
  that fails is reported in the diagnostics log and pruning continues with the other candidates. The copy
  is written under a temporary name and swapped in only when complete; a failed copy leaves the previous
  file in place. It happens before any typing, and a failed backup is not a reason to refuse to open the
  notes.
- **A backup is checked before it is trusted.** `PRAGMA quick_check` runs on each freshly written daily
  copy, and on a fresh `Back up now` copy, before pruning; a passing copy clears any previous failure
  marker. A copy that fails stays in the folder labelled `failed check` with Restore disabled, and a
  small marker file in `backups/` naming the failed copy freezes both the count tiers and the byte
  ceiling until a later freshly written copy passes — new backups keep being written while the freeze
  stands. Because the marker lives on disk, the freeze survives restarts; an existing, failed, or
  unchecked copy cannot clear it. Settings shows a persistent,
  non-dismissable warning above the list naming the affected copy and the newest copy that has not failed,
  with `Back up now` and `Open folder` actions; a marker sits beside the Settings button in the sidebar
  and one note appears at startup, with no modal dialog. When the byte ceiling is crossed under the
  freeze, one line says older backups are kept until a new copy passes.
- **The database file shrinks only after a verified backup.** Right after a daily copy is written and
  passes `quick_check`, before the first snapshot, the worker asks core to vacuum the live database when
  its freelist holds strictly more than one fifth of the pages; the plain `VACUUM` preserves the graph and
  WAL mode and leaves no schema change. At or below the threshold the file is left alone, and no vacuum
  runs when the day's copy was not written, failed, failed verification, or while a check-failure freeze
  marker stands. A vacuum failure is logged and does not stop the notes from opening; vacuum never runs
  mid-session.
- **A past day nobody wrote in leaves no trace.** `shows_day` keeps the newest day — that is where the
  cursor goes — and every day before it only when it has blocks. The column is a record of what was
  written, not of the calendar, and it fills itself: while it is shorter than the window it pulls older
  chunks (three at most, and before the window appears, because each pull resets the model and doing
  that after the caret is granted loses it).
- **A reference row's "from …" label goes to the block.** It opens the block's page or journal day and
  puts the caret in the block, through the same `open_block` path a search hit uses; a `[[link]]` inside
  the row still goes to *that* page. The target sits over the label rather than inside it, because a
  MouseArea nested in a Label is not reliably hit.
- **The shell speaks its names, and the notes have a size.** Every custom control carries an `Accessible`
  name and role: the fold control says Fold/Unfold by state, a task box on a block or agenda row is a
  CheckBox named `Task: <block text>` whose checked state is done, a plain block offers no gutter control,
  the star says Star/Unstar with the page name, and the glyph-only buttons (page menu, sidebar toggle, theme,
  window controls, date-picker arrows) carry written names. The star, the page menu, Block + on a board, the
  top-bar toggle and the pinned sidebar controls join the Tab chain in visual order and activate with
  Enter or Space; `QuietButton` and the custom items paint a 2 DIP `theme.accent` ring while focused.
  Tab and Backtab inside a block editor are still indent and outdent, so the route out is `Ctrl+K` and then
  Tab. Favourites and Recent are one Tab station with Up/Down; a long collection does not flood the chain.
  Settings offers a note text size beside the font family, 12 to 24 DIP with a visible value and minus/plus
  buttons, stored as `note_size` and read by the worker in every snapshot. The editor, rendered notes,
  agenda, references and search block results bind `font.pixelSize` to `journal.note_size`; chrome and
  headings do not scale. A task box or dump selection icon that is drawn smaller than 24 DIP grows its
  mouse or tap target around the same centre (the task box's 5 DIP each way still leaves the text start
  alone). There is no screen-reader run in this environment: the coverage is the properties, the keyboard
  path, and CI.
- **A read-only row is rendered, not styled.** The agenda and reference rows are `Label`s with rich text
  from the `html` role: the scan's dim spans are dropped, so the row reads as finished text, and its links
  navigate on a plain click.
- **The diagram is drawn under the fence, at its natural size.** A small graph stays small; only a wide
  one is scaled down, and a very tall one is capped. A fence that does not parse keeps its code and adds
  one muted line, produced only after the typing pause so half-typed diagrams do not flicker.

## Reaching a day

The sidebar's **Go to date** control opens the calendar and opens the chosen day as a page, past or future. A day that
was never written shows its heading and an empty block without creating a page row; the first keystroke
creates the row and the block together. A written day shows its blocks and linked references, and never the
agenda. The Journal button returns to the column with the same days loaded.

## Remote work

A journal day carries a saved mode — **Remote**, **Office**, or no saved mode (effective office: a day
is office unless a remote mode is saved) — set from its heading in the column or its day page's header
through one `DayModeControl`, a Remote switch. Office is assumed and has no control: the switch is off
when the saved mode is not remote, turning it off clears the saved mode rather than writing office (the
day stores nothing), and turning it on saves remote. A press always flips the day; there is no no-op.
For 350 ms after a press on a day's Remote switch, whether on a journal heading or on a day page
header, the journal column is non-interactive and its scrollbar disabled, so a hand that drifts
during the write's rebuild cannot scroll the journal column or the day page; the column recovers by
itself once the window passes.
The control is captioned `Remote` in every state, with a fixed-size track and thumb: on is the accent
fill, the thumb at the right and a bold caption; off is an outlined track with the thumb at the left
and a muted caption, so the two states differ without colour alone. Hover tints only the off track, the
2 DIP accent focus ring hugs the outside of the track, and nothing animates, so the date beside it
never reflows. It is one checkable control with the role of a switch, the name `Remote, <long date>` plus
`, planned` on a future day, and the state in its checked flag; a flip is announced to assistive
technology as `<long date> remote` or `<long date> office`, with `, planned` when it plans a future
day, and focus returns to that date's switch after the write rebuilds the column. The control says
nothing about whether the day has notes.
Both surfaces write the same date-keyed saved mode, outside app undo; an import's modes undo with its
blocks. The journal writes only remote or no saved mode; explicit office is written only by the
statistics page's calendar, and by data saved before this control, which is what keeps a planned office
day reachable and the strip's `+N office planned` and the forecast's `plannedOffice` honest. A future
day's page header shows `· planned` after the date while its switch is on, since the column ends at
today and a future day is only ever on its own page.
`Ctrl+Shift+R` is a window shortcut: it toggles the day of the block that holds the caret (the
delegate exposes `rowDate`/`rowDayMode`/`rowWritten`), the open date on a day page through
`page_day_mode`, the focused calendar cell on the statistics page through the calendar (the host holds
its date, written flag and effective mode, so the toggle follows the date across a quarter change), or
— with no editor focused — the day of the current block row in the journal, between
remote and office over the saved mode (remote → no saved mode; no saved mode or office → remote). A
successful toggle announces itself in the note line
(`<date> remote`, with ` (planned)` for a future date judged against the calendar payload's echoed
today on the calendar, and ` — will count once the day has notes` for a
marked day with no text blocks). Where no day is in view (a board, a named page, Settings, the statistics
page without a focused calendar cell, or the search results) it changes no mode and refuses in the note line (`show_note`, the surface a
refused rename already uses), never in the error pane; in Settings the page scrolls to that note so the
refusal is actually seen, and on the statistics page the note sits at the top, already in view. Marking an
empty day stores the mode and creates no page row.

A slim strip above the journal column shows the current calendar quarter's label, the two-decimal remote
share, `N of M written days`, and a proportional mini-bar of that fact; only when future planned days
exist in the quarter does it add the muted segment (`+12 remote planned`, `+3 office planned`, or both).
Clicking the strip opens the statistics page. The counts come from `remote_current`, `remote_forecast`, and
`remote_history`, which the worker computes per snapshot from core queries as of today: only journal pages
with at least one block whose content is not whitespace count toward the fact, and only up to today — a
future day written ahead of time is planned, not done. The strip is shown only in the journal view.

The statistics page (`RemoteStatsPage.qml`) is a place over the column in Settings style, non-modal, with
`Esc` back and focus restored to whatever opened it (a window `Escape` shortcut carries the key past a
focused cell, whose own handler would otherwise strand it). Its hero is the fact — large percentage,
remote and office written counts, bar — then the forecast block (planned counts, remaining
calendar days, and the remote share of known days, labelled as such), then the quarter calendar
(`RemoteCalendar.qml`, below), then the quarters table (fact,
inline bar, current row highlighted) and the cumulative total, with the footnote that only written days
count toward the fact. Everything on it scales through `theme.scaled`/`theme.dvalue` inside a `Flickable`.

The calendar paints only the `remote_calendar` echo: the quarter label, the three months of the shown
quarter (wrapping to one per row when they do not fit), a counts summary built from the payload's
`counts` alone and never by counting days in QML, and a one-line legend. A day cell is a checkable
button toggled by click, Space or Enter against its effective mode — effective remote writes explicit
office, anything else writes remote — with `host.rebuilding` set first and the announced
`(planned)` judged against the echoed today. Cells encode without colour alone (filled and bold for
effective remote, bordered for explicit office, plain for the default, a dot for written including a
written-ahead future day, a ring for today, an inner accent ring for keyboard focus, hover only off
the filled state), and each carries an accessible name with its long date, effective mode in words,
planned and written state. The calendar is one Tab station with cells out of the Tab chain; arrows,
Home/End and PageUp/PageDown (three months, position kept, day clamped) move a rolling focus held by
date on the host, crossing quarters by asking the bridge to shift. Opening the page resets the offset
to today's quarter. Shift and reset are emitted only once `journal.ready` (M3, above); the offset's
survival across a day-mode change is exercised end to end by the live test's navigate-then-toggle
step (M2).
Settings' **REMOTE WORK** section no longer lists the history: it shows the current-quarter line and a
`Remote work statistics` button that opens this page.

## Writing links

Typing `[[` opens a completion list beside the caret, and so does an unterminated `#tag` token: the bridge's
`link_query` (core's `open_completion`) names the kind, the range to replace, and the query, and QML asks
the worker for that kind's candidates. The ranking is core's `completion_candidates` query, never a filter
in QML: exact case-insensitive, then prefix, then substring matches, most recently opened first inside
each level (the sidebar's visit counter; never-opened last), ties by name — so an empty query leads with
recency. At most eight names come back with the total match count; when there are more, a non-selectable
`+N more` row says so and Up/Down/Enter keep working on the eight shown. When a `[[` query matches no
name, the menu adds one leading, selectable row that reads `Create page “X”` (`linkCreateName`); Enter or
a click inserts `[[X]]`, and a matching name suppresses the row so a page called `Proyecto` can never be
created beside `Proyecto Alfa`. A query with brackets or a line break is not offered for creation. A `#`
menu only ever offers names writable as one tag token — a page with spaces is never inserted as
`#Dos Palabras` — while a written day is offered in both, its date being a legal tag, and `#` never gets a
create row. Up/Down move the highlight over the create row and the names, Enter or a click inserts
`[[Name]]` or `#Name` and puts the caret after it (no brackets round a tag), and Esc leaves the text
exactly as typed. A non-empty query with no match still closes as `[[query]]` or `#query`, so saving
creates the page; an empty query closes inserting nothing. The list takes no focus, so typing keeps
working, and it does not open inside inline code or a fence. While the slash menu is up it wins, as
before, and the completion menus stand down.

## Moving the caret

With no selection, Up on a block's first line moves the caret to the end of the previous editable block,
and Down on its last line moves it to the start of the next; within a multi-line block the keys stay in the
text. Headings, agenda rows, references and result rows are skipped, and the first or last editable block
leaves the key to the editor. Shift keeps its selection meaning, and an open slash or link menu owns Up and
Down while it is up.

## Keyboard shortcuts

`Ctrl+K` focuses search and `Ctrl+B` toggles the sidebar from anywhere in the window (outside a modal
dialog, and except where the board canvas's web content holds keyboard focus); `Ctrl+Z` /
`Ctrl+Shift+Z` were already window shortcuts. `Ctrl+Shift+S` opens the schedule picker for the live
`editingRow`, or — with no editor focused — for `focusRow`, provided that row exists on screen and is a
block; it never invents a row, and in Settings (or on the board, or in the search results) it opens
nothing. The help entry names that current-block scope ("the block being edited, or the current
block row"); it does not spell out the Settings/board/search-results exclusions above, or the
modal-dialog and text-field stand-downs, which govern here. `Ctrl+.` folds the current block under
the same scope and claiming, with one difference: a leaf or a missing current row refuses in the
note line instead of vanishing, and behind a modal dialog it does nothing at all.

The shortcuts help is a `ThemedDialog` like the rename dialog. `Ctrl+/` opens it anywhere a modal
dialog is not already open and the board canvas does not hold keyboard focus; `?` opens it
only when focus is outside every text entry, because that shortcut is disabled — not merely guarded —
while one holds focus, so `?` still types in a block or a field. Opening it remembers the focused item
and row; `Esc` (or Close, or a press outside) closes it and `restoreShortcutsFocus()` puts focus back
on that item, or on the remembered block row when the item is gone — the unsaved-text flush on blur can
rebuild the model under the dialog, which is how the remembered editor disappears. Entries are grouped
Global, Editor, Search, and Menus, and the dialog takes no action of its own.

## Folding

A block with children shows a chevron; clicking it persists `collapsed` and omits the descendants from the
snapshot, so reopening the page or restarting the app keeps them hidden. Folding is view state, like a star
or a visit: it does not enter the undo history, and one undo never unfolds something the user folded. If the
caret was inside the folded subtree, it moves to the folded block. The chevron's mouse target is 24x24 DIP
centred on the chevron (the item grows into the guide gutter; the chevron and the text do not move).
`Ctrl+.` toggles the same fold for the current block — the live editing row, else `focusRow` — through
`toggleFold()` and `claimShortcutAction()`, exactly once between its window shortcut and delegate claim. It
flushes pending text first (stop the debounce, edit when the text differs), refuses a leaf or a missing
current row in the note line, and stands down behind a modal dialog, in Settings, on the board, in the
search results, and while a text field holds focus.

## Page actions

A named page's header has a "…" menu with **Rename** and **Delete**; a journal day shows neither. Rename
opens a dialog prefilled with the name and, on success, leaves the page in view under the new name with a
note naming how many blocks were rewritten and how many plain mentions were left. Delete says how many
linked references the page still has and disables the button while that is nonzero; a successful delete
returns to the journal with a note. Both refusals arrive in the note line, not the error pane, so the page
stays open. Undoing a rename leaves the view on a name that no longer exists, so the worker falls back to
the journal rather than showing an empty page that could recreate it.

## The settings page

A word ("Settings") in the bar opens a page over the column, the way the results view does — a place you go
and come back from, not a dialog. It shows the database path and the backups folder (both a path to read and
a `file://` URL to hand to the system file manager), the backups there are with their sizes and what each
one is for, "Back up now", restore, and Import/Export. **DATA** also shows two muted lines under the
database path: `Images` with the stored image count and total BLOB bytes (`87 · 214 MB`, or just `0` when
there are none, not `0 B`) and `Cache` with the `cache/assets/` size and the hint "Copies of images for
preview; rebuilt when needed." **BACKUPS** shows a muted line under the retention explanation with the
copy count and folder total in the same `sizeText` format as each row (`12 copies · 3.1 GB`), hidden when
the list is empty; the count is the listed copies and the total measures every regular file in the backups
folder, including leftovers, exactly as the ~4 GB ceiling does. The line under the BACKUPS heading
explains that retention keeps seven daily copies and one weekly copy for each of the last three weeks
(thirty days), seven manual copies and three of each safety kind, and that above four gigabytes only
daily and weekly copies are removed, oldest first, while manual and safety copies are kept. Each row's
kind label comes from the classified `CopyKind` (`daily`, `weekly`, `manual`, `pre-migration`,
`pre-restore`), so weekly representatives read `weekly`. A **REMOTE WORK** section shows the current quarter's
line — label, two-decimal share, and remote and office counts — and a `Remote work statistics`
button opening the statistics page, where the quarter history lives. An **ABOUT** section at the bottom
names the build
(`LogNotes <version>` from `CARGO_PKG_VERSION`), the platform from `Qt.platform.os`, a one-line description
and the MIT licence. The version is read from the build; QML never hardcodes a number.

The storage figures are computed on the worker when Settings opens and refreshed after a manual backup or
restore, so the window never blocks on the folder reads; while a read is pending the value shows `…`, and
an unreadable folder or aggregate shows `unavailable` or nothing rather than a false zero. Bridge properties
carry `-1` for an unavailable value: `image_count`/`image_bytes` from `Store::asset_usage`, `cache_bytes`
from `cache/assets/`, and `backup_count`/`backup_bytes` from the backup folder (`backup::usage`, the same
bytes `backup::folder_bytes` gives the ceiling).

An **APPEARANCE** section at the top holds the theme and the note font. The Theme row names the active
theme (built-in or custom) and its density, with `Change…` opening the filterable theme picker — rows
preview their own colours, custom rows carry Edit and name their base built-in, and the order is Light,
Dark, the custom themes, then the fancy built-ins alphabetical (Catppuccin, Forest, Leonida Sunset,
Nord, Rose Pine, Sakura, Sepia, Tokyo Night) — and `New theme` opening the editor. The editor is a
sub-view of the Settings page: name, base, font token, density preset, and the Surfaces/Text/States/Code
token groups with hex fields, swatches, inherited markers, per-token reset, a preview, and live contrast
validation (warn below 4.5, block saving when text on page or panel is under 2.0; the bridge re-checks on
save). The base selector lists all ten built-ins by name; a new theme proposes the active built-in as its
base, or the active custom theme's base, and changing the base mid-edit keeps typed overrides as absolute
hex while the inherited marks and any reset follow the new base. Esc with changes asks first. Custom
themes persist as JSON under the `custom_themes` setting beside the active id in `theme`, outside app
undo; an unknown id or unreadable JSON falls back to Light in memory with a notice on the notes line and
writes nothing back. The note font row names the current family ("Note font: Default") and its `Change…`
opens a filterable picker with a live preview. Where the choice is stored follows the active theme: the
legacy `font_family` setting under any built-in — so a font picked after a fancy built-in was activated
sticks until that theme is reactivated, which reapplies its preset — and the theme's own `fontFamily`
token under a custom one (no token means the legacy setting rules). Light and Dark have no preset and
never touch the legacy setting on activation. Either way it applies to
the note text only — the editor, rendered blocks, day headings, agenda and reference rows — while the
window's chrome keeps the app font. A family that came from another machine is kept in the store but not
used until it is installed: the notes fall back to the app font and the row says `(not installed)`.

Each backup row has a **Restore** button, disabled on a copy labelled `failed check`. Pressing Restore
first checks the chosen file with `quick_check` while the dialog shows `Checking the backup…`; a damaged
copy turns the dialog into a refusal (`This backup can't be restored`) naming the copy and saying nothing
has changed, with `Choose another backup` and `Close` and no red confirm button. After a passing check the
confirmation asks first, then saves the current database as `pre-restore-<timestamp>.db`, stages the chosen
file under `<db>.restoring`, checks the staged copy again with `quick_check`, opens it once to prove it is a
database (migrating an older copy there, not in place), and only then removes the live files and swaps the
new one in. A staged copy that fails its check is deleted before anything live is touched, and the dialog
shows the same refusal; a file that is not a usable database is refused the same way. A failure while the
store is open is reported in the note line and leaves the column open. A restore replaces the undo history,
and the confirmation says the current database is saved first.

Nothing on it goes through the row pipeline: these are not block edits, so they are a separate `Job` that
answers with a note (`Copied to …`, `Restored …`, `Exported 3 pages and 12 days to …`, `could not export: …`)
and the refreshed backup list. An import is the exception — it changes the notes, so it also delivers a fresh
snapshot and the column shows the imported pages without a restart.

Import asks how the folder should land: **Merge** replaces the pages and days the folder names and leaves the
rest alone (re-importing the same folder is idempotent), or **Replace all** clears every block first and lets
pages the folder does not name remain as empty addresses; Cancel writes nothing. Either mode is one
transaction and one undo step, and the note reports the counts.

A failed export/import must not blank the app: its error goes into the note line, not into `error`, which
puts the error card over the column and says the notes could not be opened.

The export folder is chosen with Qt's `FolderDialog`, which cannot be driven headlessly — so the live test
calls the invokable the dialog would call, and everything after the dialog is the real path. Before an
export replaces anything, `folder_has_notes` is asked, and a confirmed export is a second, explicit step: an
export is meant to be the safe copy, so it never overwrites notes without being asked.

`⚙` is not used for the button: the gear resolves to the colour emoji font on this system and is drawn in
its blue, so the button is a word, matching "Journal" beside it.

## Agent bridge

A local MCP adapter (`lognotes-mcp`) talks to the running app over a loopback HTTP channel. The app is the
only writer: the bridge hands each request to the worker, which calls the same `Store` as every UI command.
An agent write is one composite undo step, so `Ctrl+Z` can take back a whole consolidation.

The listener binds `127.0.0.1` on an ephemeral port after the store is ready. It writes
`lognotes-agent.json` beside the database with the port, a per-launch random token, and the process id;
the file is user-only (0600 on Unix). Requests need `Authorization: Bearer <token>`. The token is never
logged, and a stale file after a crash grants nothing because the next launch replaces both the token and
the port. Closing the app closes the listener; the MCP binary then reports “LogNotes is not running”.

The only write tool is `apply_project_consolidation`; reads are `get_project_context`, `search_notes`,
`get_page`, `get_day`, `get_agenda`, and `get_backlinks`. There is no SQL, generic block edit, page delete,
settings change, backup, restore, or file access in the bridge. The tool names and JSON shapes are unchanged;
`project_context` returns the narrower #104 scope (generated content excluded), and
`apply_project_consolidation` accepts the additive optional `clear_brief` boolean and `expected_base`
object (`last_consolidated` plus `digest_hash`, or absent/null for no check).

A consolidation is refused with `editor_busy` while a block editor owns the caret. The QML editor reports
focus through `set_agent_busy`; the bridge checks it before dispatching a write. Reads remain available.
After a successful write the worker refreshes the view the app last asked for, through the ordinary
snapshot path. A failure or timeout returns an error and leaves the notes unchanged. Each applied
consolidation is logged with the project, through date, source-day count, and task counts.

## Single instance

`start` takes an exclusive lock on `<database>.lock` before it dispatches the store open. The handle lives in
the model for the life of the process, so the OS releases it on exit or crash; there is no stale file to
remove. A second launch shows "LogNotes is already running" and opens no store, with `can_restore` false so
it cannot swap files under the first; Retry takes the lock once the other window is gone. The lock helper is
covered by a unit test; the two-window message is a manual check.

## Diagnostics

`lognotes.log` sits beside the database. Its first line names the build version, the operating system, and
the data path; after that it records startup, the data-folder lock, store open and migration copies, daily
and manual backups, restores, imports and exports, applied agent consolidations with their counts, and a
panic with its location and backtrace. It rotates at 1 MiB and keeps three files. Logging is best effort: a
log that cannot be written never stops the notes from opening.

## Failure

`start()` sets `error` and leaves `ready` false when the store refuses to open; QML then shows the error
pane (message, path, Retry, **Restore a backup…** and Quit) and hides the column. `ready` is the only gate on
rendering rows, so a broken database can never look like an empty journal.

`can_restore` is true only while this instance holds the data-folder lock, so a second instance can never
swap files under the first. Restoring from the error pane opens a file dialog in the backups folder; the
unopenable database and its sidecars are kept beside the backups as `pre-restore-<timestamp>-unopenable` and
the chosen copy becomes the live file. A failed restore leaves the error pane in place with the reason and
the path of the copy that was kept.

## Packaging

The released Linux artifact is a tarball (both binaries, `.desktop`, icon, README, licence) and the Windows
artifact is a portable zip carrying its Qt libraries and both executables; README has the install steps and
the SmartScreen note. No AppImage, Flatpak, or Windows installer is built: a one-click installer waits for a
code-signing certificate, because an unsigned one adds no trust over the zip. `lognotes-mcp` has no Qt
dependency; it is shipped beside the app because the MCP configuration points at it.

## Known limitations

- Markdown styling cannot invent glyphs: while a block is being edited, a list's `-` and a quote's `>` stay
  visible, dimmed, instead of becoming a drawn bullet or a bar — they do disappear in the rendered form.
  A diagram cannot be enlarged, and it is drawn in blocks only — a summary row shows the fence as code, not
  as a picture. An image cannot be enlarged or resized either, an animated GIF draws its first frame, and
  a remote `http(s)` image is never fetched: it renders as its alt text. The slash menu lists the commands the app has; markdown marks are typed, and a code block
  can be started either by typing ``` or from the menu.
- Backspace at the start of a non-empty block does not merge it into the previous one: only an empty block
  is deleted. The composite merge is a recorded omission, not an oversight.
- The focus restoration is index-based; a keypress that changes the row count between snapshot and
  rebuild can land the caret one row off.
- `cursorPosition` from QML is a UTF-16 offset while the core splits at UTF-8 byte boundaries; they agree
  for BMP text and diverge for characters outside it (emoji), where a split lands on the nearest boundary.
- While keyboard focus is inside the board canvas, the embedded web view's page may take the key event
  before QML does, so the window shortcuts (`Ctrl+K`, `Ctrl+B`, `Ctrl+Shift+R`, `Ctrl+/`, `Ctrl+.`,
  `Alt+Left`, `Alt+Right`) may not reach the shell until focus leaves the canvas. The canvas keeps its
  own keys and undo; reaching the shell shortcuts from the canvas would mean teaching the bundle to
  forward them, which this change does not do.

## Live testing

The same scenario runs in `.github/workflows/livetest.yml` on a schedule under Xvfb, with the software Qt
backend, and uploads its screenshots. It is non-blocking until it has a stable streak; the local `make
livetest` remains the authoritative run.

`--livetest-diagnostics` is the PR gate's deterministic diagnostics path: it seeds a journal with a link
at rest, boots the window offscreen, waits for the model, hovers that link, and checks the QML
diagnostics — startup bindings (the themed dialogs and shortcut contexts) and the hover path — with no
keyboard input. An offscreen window can miss activation on a CI runner, so keyboard steps there fail at
random; this path fails only when a QML diagnostic is printed. The full scenario and navigation scenario
keep their diagnostics checks on pushes to `main` and in the scheduled GUI workflow.

The scenario also calls the running app's loopback bridge: it checks project context, refuses a write with
`editor_busy`, applies a digest and a task, reads the result back, and undoes it once. It screenshots the
project page before, after, and after the undo. The bridge test uses the same control file and endpoint the
MCP binary uses.

The window can be driven without a person at the keyboard, which is how its input handling gets checked:

```
make livetest      # build and drive the window, screenshots in $TMPDIR/lognotes-livetest
make test          # every unit test
make build         # the app, debug
make release       # the app, release
make run           # the app itself, on your display
```

The Makefile exists for two reasons: every build runs in its own cgroup slice with a memory cap, because
a cargo build inside the desktop's own scope once got the whole session killed by oomd; and with that cap
in place it also runs with six jobs, which took the driven run from about three and a half minutes to
one. `make run` is the exception — it is the app you are looking at, so it stays in your session.

It writes to a throwaway database under `$TMPDIR/lognotes-livetest`, loads the same `main.qml` the app
loads, and drives it through the real input path: typing, Enter, Tab, Shift+Tab, Ctrl+Z, a mouse click on
a block, scrolling the column to its end to pull in an older chunk, Ctrl+Enter to make and toggle a task,
Ctrl+Shift+S then Enter to schedule it, the task box toggling done, `/Remove task` clearing a task's state
and date in one undo, clicking the agenda checkbox to complete it, typing
`[[My Project]]` to create and link a page, opening that page from the switcher, expanding its unlinked
mentions, typing `**bold**` and `code` and reading back the *formats* the editor applied, leaving the block
to see it render and clicking it to see its marks come back, typing immediately after that click and again
after Enter to prove no keystroke is eaten, typing ``` in a fresh block to start a code block, starting one
from the slash menu and clicking the empty fence open again, building the
fence with plain Enter once it is open and checking the diagram it drew, a fence that does not parse and the
one line it reports, opening the quick switcher with Ctrl+K to find a page and then a block, a python fence read back as
coloured HTML, starring a page and reading the sidebar back, hiding the sidebar with Ctrl+B, switching
the theme to dark and back through the picker, creating a custom theme in the editor (preview, token
reset, contrast warning and block, Esc discard), applying it, changing its density to Spacious, the
unknown-theme fallback, applying each of the eight fancy built-ins from Settings with a journal
screenshot of each, asserting the stored preset font (Tokyo Night's picker change, reactivation, and
Light keeping the written font), the picker order with customs before the fancy built-ins, and a
Nord-based custom theme (mid-edit base change, token reset to the Nord value, footer name) before
returning to Light, and `Ctrl+Shift+T` opening the quick picker, clicking a link in a block at rest and typing on the page it opened, typing `/`
to open the command menu and Enter to run what it highlights, narrowing it with another letter and reaching
the next command with Down, Esc leaving the token as typed, `/scheduled` through the calendar and one
Ctrl+Z taking its date and its text back together, and clicking the date link it wrote to open that day as a
page. Settings then backs up now, exports, imports a folder in Merge and Replace-all modes, restores a second
database and checks the pre-restore copy, drives `#` tag completion (opening and filtering, Enter inserting
`#Name` with the caret after it while the menu never takes focus, Esc leaving the text, no menu inside
inline code or a fence, a spaced page not offered, a new tag creating its page, a written day offered as
a tag), `[[` ranking where the more recently opened prefix wins, and a `+N more` row when matches pass
the eight-row limit, and closes with a pending debounce. Each step is checked against the
stored rows and depths, and every step saves a PNG so a human (or a reviewing agent) can see the rendered
window rather than trust a passing assertion.

The image steps run on a page of their own: a synthetic image-only clipboard pastes and draws, one undo
removes the reference, text and image-plus-text clipboards paste the text, dropped files append in order
with the non-image refused by name, a drop on the heading does nothing, `/Image` replaces its token with
a picked JPEG and refuses a renamed file by name, and an image-only block keeps its reference editable.
The native picker and the drag itself are the halves no harness can perform — a modal dialog would block
the run — so those steps drive the host functions the picker and the drop target call.

The slash-command steps assume no row on purpose: a synthetic click lands unreliably under this compositor
(a dozen earlier steps already fail that way on the base commit), so each one reads the store once and finds
its block by content — "the block that holds today's link" — rather than by an index it cannot trust.

Three habits keep the run honest, after a stretch of steps that passed on one run and failed on the next:

- **`settle()` instead of sleeping.** It waits for the store to answer, then outlasts the 250 ms debounce,
  then waits for the model to stop changing. A fixed sleep either read mid-rebuild — when the delegates
  have been destroyed and not rebuilt — or was too short for the store to open at launch.
- **Find a row by its content, never by its index.** `row_with("**bold**")` looks for the block; which row
  sits at which index is the view's business and moves as rows come and go. A rendered row still reports
  its raw text, so this works whether the block is being edited or not.
- **Aim a click that is only meant to move the caret.** `click_block_at(row, fraction)` exists because a
  click at 12% of a row still landed inside a `[[link]]` and navigated — the feature working as designed,
  on a test that did not mean it.

Two harness lessons that cost a run each. `grabWindow()` races Qt's threaded render loop and can take the
whole process down inside `QRhi::beginFrame`; run the harness with `QSG_RENDER_LOOP=basic`. And Qt Quick
ignores synthetic wheel events under this compositor whatever device or phase they carry, so the "load an
older chunk" step drives the column to its end through the ListView rather than pretending to scroll it —
what is under test is the end-of-column path, not Qt's hit-testing.

`--livetest-error` covers the other half: it points the store at an unopenable path and asserts the error
pane appears with no rows, screenshotting it. That run is what caught the error heading being drawn in the
theme's default near-white on a cream background.

Qt key codes are a trap worth stating once: `0x01000007` is Delete, not End (`0x01000011`). A wrong
constant in the harness looks exactly like an application bug.

The `driver` feature is the boundary: without it, `src/driver.rs`, `driver_shim.cpp` and `livetest.rs` are
not compiled and the shipped binary carries no test hook. Besides the input helpers it exposes two
readers: the text or source of a named item (`named_text`, for a summary row and a diagram's URL), whether
the window is actually shown (`window_visible` — `grabWindow()` happily captures a hidden window, so the
first check of the run asserts it), the
HTML a block row renders (`row_html`), any string property of the model (`journal_property` — the theme,
the sidebar, the star), whether a named item is on screen (`visible`), and how many rows the quick
switcher is showing (`search_count`). It can
also click a real link inside a block at rest (`click_link`), found with the view's own hit test rather than
guessed at. Its block helpers address a
row and then pick the view inside it, because a block may be showing either the editor or its rendered form,
and a row with a diagram is far taller than its text. It activates its window on attach, because an input
method only delivers to an active one.
