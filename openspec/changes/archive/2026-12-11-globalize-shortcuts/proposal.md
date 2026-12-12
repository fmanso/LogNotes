# Proposal

## Why

Several window-level shortcuts only work while the caret is in a block editor. `Ctrl+K` and `Ctrl+B`
are claimed by the block delegate because `TextEdit` binds them, so neither reaches the search field
or the sidebar toggle from a rendered block, the page header, the sidebar, or Settings.
`Ctrl+Shift+R` likewise needs an editor, even on a day page, and several useful keys are undiscoverable:
there is no in-app list of what the keyboard does.

## What Changes

- `Ctrl+K` becomes a window-level `Shortcut` (`WindowShortcut`) calling `focusSearch()`, so it focuses
  the search field from anywhere in the window except where the embedded board canvas holds keyboard
  focus (Qt WebEngine may consume the key there; the board itself is not changed for this).
- `Ctrl+B` toggles the sidebar window-wide, following the VS Code precedent. It does not become bold:
  bold in this app is typing `**` in plain text.
- `Ctrl+Shift+R` toggles the remote flag of the day in view — the caret block's day in the journal,
  the current block row's day in the journal with no editor focused, or the open day on a day page —
  reusing `set_remote`. Where no day is in view (board, named page, Settings, search results) it
  changes no flag and says so in the existing note line, without the error pane.
- `Ctrl+Shift+S` opens the schedule picker for a valid current block row (`editingRow`, else
  `focusRow`) even with no editor focused, and never invents a row where none is valid. The help
  overlay states this scope.
- A shortcuts help dialog, themed like the other dialogs, opens with `Ctrl+/` and with `?` when focus
  is not in a `TextEdit` or `TextInput`. `Esc` closes it and focus returns to where it was. Its
  entries are grouped Global / Editor / Search / Menus.

## Capabilities

### New Capabilities

- `keyboard-shortcuts`: the shortcuts help dialog and its opening keys, grouped entries, focus
  restoration on close, and the current-block scope of `Ctrl+Shift+S`.

### Modified Capabilities

- `sidebar-navigation`: `Ctrl+B` toggles the sidebar outside the block editor as well as in it.
- `remote-work`: `Ctrl+Shift+R` works from a day view with no editor open, and refuses in the note
  line where no day is in view.
- `window-chrome`: `Ctrl+K` focuses the top-bar search field from outside a block editor.
- `dialog-presentation`: the shortcuts help dialog uses the shared themed presentation.

## Impact

- `lognotes-qt/qml/main.qml`: window `Shortcut`s for `Ctrl+K`, `Ctrl+B`, `Ctrl+Shift+R`,
  `Ctrl+Shift+S`, `Ctrl+/`, and `?`; delegate handlers for the first four become consume-only so the
  window shortcut is the single action; a `toggleRemoteDay()` / `scheduleCurrentBlock()` pair shared
  with the no-editor paths; a refusal through the existing `journal.note` line; and the help dialog.
- `lognotes-qt/src/journal.rs`: a `show_note` invokable so QML can reuse the note line the rename
  refusals already use.
- `lognotes-qt/src/livetest.rs` and `driver.rs`: `Ctrl+K` from a rendered block and from Settings,
  `Ctrl+B` outside the editor, remote/schedule shortcuts without an editor, the Settings refusal, and
  help open/close with focus restoration.
- `lognotes-qt/SPEC.md` and `README.md`: the new scope of the four shortcuts, the help dialog, and
  the board-canvas limitation.

Out of scope: fold by keyboard, slash commands, tag completion, ranking, history, accessibility,
and splitting `main.qml`.
