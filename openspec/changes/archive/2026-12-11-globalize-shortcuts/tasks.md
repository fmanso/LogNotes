# Tasks

## 1. Window shortcuts

- [x] 1.1 Add a window-level `Shortcut` with `WindowShortcut` context for `Ctrl+K` calling
  `focusSearch()`, and make the block delegate's `Ctrl+K` consume-only (the window shortcut is the
  single action; `TextEdit` must not also delete to end of line).
- [x] 1.2 Add a window-level `Ctrl+B` that toggles the sidebar outside the editor too, following the
  VS Code precedent; keep bold as typed `**` text, and make the delegate's `Ctrl+B` consume-only.
- [x] 1.3 Make `Ctrl+Shift+R` actionable from the day view (journal or date page) with no editor
  open through one shared `toggleRemoteDay()` reusing `set_remote`; where no day is in view, refuse
  in the existing note line with no flag change and no error pane. Add the `show_note` invokable the
  refusal reuses.
- [x] 1.4 Make `Ctrl+Shift+S` open the schedule picker only for a valid current block row
  (`editingRow`, else `focusRow`, checked against the rows on screen), never inventing a row; keep
  the editor path through the same window shortcut.

## 2. Shortcuts help

- [x] 2.1 Add a themed shortcuts help dialog (`ThemedDialog` presentation) grouped Global, Editor,
  Search, and Menus, stating the `Ctrl+Shift+S` current-block scope.
- [x] 2.2 Open it with `Ctrl+/`, and with `?` only when focus is not in a `TextEdit` or `TextInput`
  (the `?` shortcut is disabled while a text entry holds focus, so `?` still types there).
- [x] 2.3 Close it with `Esc` and return focus to the item — or the block row, when that item is
  gone — that held it before the dialog opened.

## 3. Livetest and docs

- [x] 3.1 Extend the livetest: `Ctrl+K` from a rendered block and from Settings, `Ctrl+B` outside
  the editor, `Ctrl+Shift+R` and `Ctrl+Shift+S` with no editor open, the Settings refusal for
  `Ctrl+Shift+R`, and help open (`Ctrl+/` and `?`) plus `Esc` close with focus restored. Verify
  each new PASS line appears.
- [x] 3.2 Update `lognotes-qt/SPEC.md` (shortcut scope, help dialog, board-canvas limitation) and
  the README search/remote lines.

## 4. Verification

- [x] 4.1 Run `make lint` (or format and clippy on the touched targets if the lint target is blocked
  by pre-existing spec-coverage failures), `make test`, and `make livetest`; report exact results.
  Lint and tests pass; the livetest passes under the offscreen platform (177 PASS, 0 FAIL) — under
  this Wayland desktop session the synthetic window never activates, so window shortcuts are not
  delivered and pre-existing click/menu steps fail as they do on the base commit.
