# Design

## Where history lives

The stacks live in QML window state, not in `JournalRust`, the database, settings, or the undo stack.
History is a property of the window that is open, not of the notes: the journal model already owns the
view it is showing (`journal.view`, `journal.page_name`, `journal.view_query`), while the caret, the
editor's text offset, and the journal's first visible row are QML state. Keeping the entries beside the
caret avoids threading view-only values through the worker and guarantee that a restart, which creates a
new window, starts empty.

`backStack` and `forwardStack` are JS arrays reassigned on every change, because mutating an array in
place does not notify QML bindings. The cap is a constant 50; a push appends and drops the oldest.

## What an entry holds

```
{ kind: "journal" | "page" | "board" | "search",
  name: page or board name, or a date for a day page,
  query: the full-results query for kind "search",
  blockId: stable block id, -1 when the view had no block caret,
  cursor: UTF-16 text offset in that editor, 0 otherwise,
  loadedDays: journal chunk size, 0 outside the journal,
  firstRow: first visible journal row, 0 outside the journal }
```

An entry is captured when the view is *left*, not when it is entered, so the caret and scroll state are
the ones the user last saw. Back pops the newest back entry, pushes the captured current view onto
Forward, and restores the popped entry. Forward does the mirror. A new destination clears Forward before
the change.

## What counts as a step

The navigation wrappers are the only place that push: `openPage` (links, sidebar collections, page hits,
result rows, the date picker), `goJournal`, the full-results step, `openSource`, the block hit in the
search field, and the board card. Each compares the target destination with `destinationOfView()`; the
same destination runs without pushing and without clearing Forward. The outline/board switch calls the
journal directly, so it updates the page's remembered view without a step.

The board card is the awkward path: the canvas calls `bridge.openBlock`, which names a qinvokable on the
journal model. That method now publishes a `board_open` request instead of switching mode itself, and QML
watches it, records the step, and runs the real open. That keeps one stack rather than a second history
in Rust.

## Flush on leave

`flushUnsaved()` already writes every pending row with `save_now` (a `Flush` job that waits for the
worker, bounded at 2 s) and is what closing uses. Leaving also stops the focused editor's debounce before
that flush. A board is left through the same path closing uses: run `window.lognotesFlush()` in the page,
wait one 250 ms turn, then run the queued navigation. Capturing the outgoing entry happens before the
wait; the restore happens after it.

## Restore

After the target snapshot lands, the window resolves `blockId` through a journal qinvokable that scans
the current rows (hidden children of a folded parent are not in them), positions the journal at
`firstRow` when there is no block, and calls the existing `focusBlock` with the stored offset. A missing
or hidden block falls back to the first editable row in the same view, so focus never leaves the window
or jumps to another page. Search results and boards carry no caret.

The journal day chunk is restored by a qinvokable that extends the journal's date list to the remembered
size in one dispatch, so Back to the journal reloads exactly the days that were there.

## Search

Full search results are included. They are already a first-class mode (`Mode::Search(query)`) whose
snapshot is the whole results column, and the query is rendered in its heading. Restoring the mode with
the stored query needs no change to the search model, so the entry stores the query and reopens
`open_search`; the field stays clear and no block caret is invented. The preview overlay is not a
destination and never pushes.

## Mouse buttons

X1/X2 are left out. QML has no window-level mouse filter that could see extra buttons without a
full-window `MouseArea`, and such an area would compete with the column, the sidebar, and above all the
embedded canvas for every press. The keyboard and the sidebar buttons cover the feature without that
risk.

## Why a new spec

`journal-navigation` owns reaching a date and the journal's single-step return. History is cross-view:
pages, boards, day pages, search, and the journal all participate, and the rules about layers, flushing,
and caret identity are not date rules. A new `navigation-history` capability keeps that boundary honest;
`journal-navigation` keeps its date entry behaviour unchanged.
