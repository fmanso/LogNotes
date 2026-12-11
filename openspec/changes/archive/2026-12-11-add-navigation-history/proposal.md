# Proposal

## Why

The app has no navigation history: following `[[links]]` page to page can only be undone by going back
to the Journal, hunting in Recent, or searching again, and there is no way to redo a step. The Journal
promises to return keeping the column's place, but that is single-step memory for one destination only.

## What Changes

- The window keeps session-only back and forward stacks of column destinations: the journal, a page in
  outline or board view, a day page, and the full search results with their query. Each entry remembers
  the caret's block by stable block id, the text offset when an editor was active, and the journal's
  loaded days and first visible row.
- A change to a different destination pushes the current one and clears the forward stack. Layers over
  the view do not push: editing, folding, indenting, the theme, the sidebar toggle, Settings, and the
  help. Switching one page between Outline and Board is not a step either; it updates that page's
  remembered view so Back leaves the page for the view before it.
- Leaving a view writes pending editor text (debounce included), and leaving a board drains the canvas's
  debounced document save before the canvas is destroyed. On return the caret lands on the remembered
  block by id at the remembered offset, or on the first editable block when the block is gone or hidden
  by a fold. Search results restore with their query and without a caret.
- `Alt+Left` goes back and `Alt+Right` goes forward at window level, claimed in the editor as well so
  `TextEdit` does not eat them for its own line movement, and standing down behind a modal, the help, or
  Settings. The board canvas may take the key first; that documented exception stays.
- The sidebar's pinned section gains Back and Forward beside Journal, New board, Go to date, and
  Settings, enabled only when their stack has an entry. The top bar is untouched.
- The shortcuts help lists both keys in Global.

## Capabilities

### New Capabilities

- `navigation-history`: the session back and forward stacks over column destinations, what counts as a
  step, and how leaving and returning flush and restore the view.

### Modified Capabilities

- `sidebar-navigation`: the pinned section offers Back and Forward with their enabled states and click
  behaviour, while the top bar gains no navigation control.
- `keyboard-shortcuts`: `Alt+Left` and `Alt+Right`, their guards, the editor claim, the board-canvas
  exception, and their place in the Global group of the help.

## Impact

- `lognotes-qt/qml/main.qml`: session stacks, destination capture and restore, navigation wrappers, the
  board leave flush, the two pinned buttons, and the two shortcuts.
- `lognotes-qt/src/journal.rs`: the search query as view state, journal chunk restore, block-id lookup,
  first-editable lookup, and the board card's open request as a view signal so QML can record the step.
- `lognotes-qt/src/livetest.rs`, `lognotes-qt/src/driver.rs`, `lognotes-qt/driver_shim.*`: a dedicated
  navigation scenario with its own store, plus key constants and root-state reads it needs.
- `lognotes-qt/SPEC.md`: the shell and shortcut notes describe history, the 50-entry cap, and the
  session-only lifetime.
- No store schema, command, undo entry, or setting is added. The core ranking on page rows is untouched.
