# Design

## Context

`lognotes-qt/qml/main.qml` is the single QML document loaded by `lognotes-qt/src/main.rs`
(`qrc:/qt/qml/com/lognotes/app/qml/main.qml`) and the only root object the driver grabs
(`engine.rootObjects().first()`). It is registered in `build.rs` through
`CxxQtBuilder::new_qml_module(QmlModule::new("com.lognotes.app").qml_file("qml/main.qml"))`.

The task that dispatched this slice quoted 4,720 lines. That was the file before slice 5 merged. At
`fdae8d0` (PR #46, accessibility and note size) it is **5,987 lines**. The map below is measured on
`fdae8d0`, not on the older number.

## Goals / Non-Goals

**Goals:**

- One file per visual responsibility, each below ~2,000 lines; `main.qml` becomes the shell composition
  and comfortably below 2,000.
- No behavior change: the same object names, accessible names and roles, focus ring, focus choreography,
  shortcut semantics and guards, visible text, and sizes.
- Registration through `QmlModule::qml_files`, so the Rust build, Linux CI and Windows CI compile the same
  tree.

**Non-Goals:**

- New abstractions that change semantics. Where a piece cannot move without redesigning behavior, it stays
  and the block is recorded.
- Any Rust change other than the QML file list in `build.rs`.
- Fixing the two known slice-5 follow-ups (every `QuietButton` is a Tab station; the note-size/font-family
  write is dropped before the first snapshot). They are noted, not touched.

## File map

The line counts are the source region measured at `fdae8d0`. A file gains its imports and its property
API when moved, so the delivered count is a little larger; `main.qml` loses the same regions plus the
wrappers it keeps.

| File | Lines moved out of `main.qml` | Responsibility | Root state it reads |
| --- | ---: | --- | --- |
| `main.qml` (after) | 5,987 → 1,979 | `ApplicationWindow`, one theme instance, window state, shortcuts, model wiring, column `ListView`, file dialogs | all of it |
| `Theme.qml` | 25 | the one palette, keyed by `darkTheme` | none |
| `QuietButton.qml` (base) | 52 | the window's only button, focus ring, Enter activation | `shellFocusTaken` |
| `WindowControl.qml` (base) | 116 | the Windows frame glyphs and hit areas | `shellFocusTaken` |
| `ThemedDialog.qml` (base) | 32 | the themed modal panel and overlay | none |
| `QuietField.qml` (base) | 17 | the themed text field | none |
| `SlashMenu.qml` | 87 | the block-command popup | slash state, `pickSlash`, `closeSlash` |
| `LinkMenu.qml` | 92 | `[[`/`#` completion and `+N more` | link state, `commitLink`, `closeLinkMenu` |
| `PageMenu.qml` | 50 | Rename/Delete menu | page action name; opens the two dialogs |
| `SearchPanel.qml` | 128 | the results panel under the search field | search model, selected, message, first block |
| `DatePopup.qml` | 290 | date picker, calendar, schedule/insert/cancel | `slashPending`, `openPage`, focus fields |
| `DumpDialog.qml` | 332 | dump preview, selection, accept/reject | dump state on the root; owns its line model |
| `SettingsPage.qml` | 396 | Appearance, Data, Remote work, Backups, Move notes, About | settings/open, pending restore, helpers |
| `FontDialog.qml` | 237 | font filter, preview, list, apply | font families, note size, installed check |
| `NewBoardDialog.qml` | 57 | the New board dialog | owns its name field |
| `BlockPicker.qml` | 55 | search and add/relink a card | owns its model; calls the board |
| `ImportModeChooser.qml` | 62 | Merge / Replace all / Cancel | `pendingImport` |
| `RenamePageDialog.qml` | 69 | rename page | `pageActionName` |
| `DeletePageDialog.qml` | 57 | delete page and its linked count | `pageActionName` |
| `ConfirmRestore.qml` | 53 | restore confirmation | `pendingRestore`, `pendingRestoreName` |
| `ConfirmReplace.qml` | 52 | export-over-notes confirmation | `pendingExport` |
| `ShortcutsHelpDialog.qml` | 127 | the shortcut table | focus return is the root's |
| `TopBar.qml` | 139 | wordmark, sidebar toggle, search field, Windows controls, search debounce | `sidebarOpen`, search handlers |
| `Sidebar.qml` | 398 | pinned Journal/Back/Forward/New board/Go to date/Settings, Favourites, Recent, theme | history, page list, `isCurrentPage`, `openPage` |
| `PageHeader.qml` | 145 | title, star, page menu trigger, Outline/Board, Block + | page name/star/view, `leaveView` |
| `RemoteStrip.qml` | 52 | quarter label, share, written-day counts | `remoteValue` |
| `BoardView.qml` | 77 | `WebEngineView` + `WebChannel`, document/theme/block pushes, card open | `namedPageHeaderVisible` anchors, open picker/block |
| `BlockRow.qml` | 762 | heading, indentation, fold, marker, schedule chip, editor, rendered text, agenda/reference/result rows, diagram | the whole focus/unsaved/slash/link protocol |
| `ErrorPane.qml` | 84 | unreadable-store pane and the two note labels | `restoreBackupFile` trigger |

`main.qml` after the split: the window root, `Theme { id: theme }`, the state properties and functions
(about 1,200 lines), the shortcut table, the column `ListView`, the file/folder dialogs, and one-line
adapters for the four leaf components. **Delivered: 1,979 lines**, under the ~2,000 ceiling; no moved file
except `BlockRow.qml` (775) is close to it.

## Ownership

The root keeps anything that must survive a delegate rebuild or that several surfaces share:

- the theme choice (`darkTheme`), note font, font families and note size;
- focus state: `focusRow`, `focusCursor`, `wantsFocus`, `rebuilding`, `focusRetries`, `editingRow`,
  `focusTerm`, `pendingTerm`, `unsaved`;
- the slash state (`slashRow`, range, items, selection, anchor, text, saved text, pending command) and the
  link state (`linkRow`, editor, save timer, range, query, items, total, selection, anchor);
- search state, sidebar collections, history stacks, settings/pending import/export/restore, dump state,
  and the shortcut claim (`shortcutActionDone`, return item/row);
- every window-level `Shortcut`, because it sees keys outside a focused editor.

A moved component receives `host` (the `ApplicationWindow`), `theme` (the palette instance) and, when it
talks to the model, `journal`. The property is named `host`, not `window`, because `Item` already has a
read-only `window` property and shadowing it breaks the control's own focus and window bookkeeping. That is the deliberate trade: the root is the one object that owns the
cross-cutting protocol, and the component owns its own visual tree, local ids, local models and local
working state. A component only reads the root state it uses; it never reaches into a sibling component's
ids.

The leaf controls keep a one-line inline adapter in `main.qml` (`component QuietButton: QuietButtonBase
{ host: root; theme: appTheme }`) so the roughly seventy call sites do not change. That adapter is the
only inline component left in `main.qml`.

## The block delegate API

`BlockRow.qml` is the riskiest move because the root drives it through `ListView.itemAtIndex`. The
component exposes exactly the surface the root already reads:

- `property alias blockEditor: editor` — the editor `TextEdit`, used by `focusBlock`, `captureViewEntry`,
  `foldCurrentBlock`, `runSlash`, and the date dialog's caret path;
- `property bool isBlock`, `isHeading`, `isAgenda`, `isReference`, `isResultPage`;
- `property int rowDepth`, `rowBlockId`;
- `property string rowDate`, `rowText`;
- `property bool rowRemote`, `rowFoldable`, `rowCollapsed`, `rowPlaceholder`;
- `function stopPendingSave()` — stops the per-row debounce. It does not write: the caller flushes, through
  `journal.edit` in the fold path or through `flushUnsaved`/`journal.save_now` when leaving a view or
  closing the window, exactly as slice 2 established.

The root never reads any other id inside the delegate. The delegate keeps the per-row debounce, the
editing/rendered switch, the fold chevron, the marker box and badge, the scheduled chip, the agenda check,
the reference/source label, the search-result page row, the diagram image/error, and the key protocol.
`index` and `model` stay delegate context properties; `list.width` becomes the `rowWidth` property.

## Registration and imports

`build.rs` changes from one `qml_file` to `qml_files([...])` listing `qml/main.qml` and every new file.
In cxx-qt 0.10 an uppercase QML file is registered as a component in the generated `qmldir`; the files
stay in the same resource directory (`qrc:/qt/qml/com/lognotes/app/qml/`), so a component file next to
`main.qml` resolves by name on Linux and Windows with no relative-import path and no hand-written qrc.
`MAIN_QML` in `src/main.rs` is untouched, so the driver still grabs the one root object.

## Order of work

Each step is one commit and the full offscreen live test is green before the next:

1. leaves (`Theme`, `QuietButton`, `WindowControl`, `ThemedDialog`, `QuietField`);
2. popups and menus (`SlashMenu`, `LinkMenu`, `PageMenu`, `SearchPanel`);
3. dialogs and Settings (`DatePopup`, `DumpDialog`, `SettingsPage`, `FontDialog`, page dialogs, import/
   export/restore confirmations, `BlockPicker`, shortcut help, error/note overlays);
4. shell (`TopBar`, `Sidebar`, `PageHeader`, `RemoteStrip`);
5. board (`BoardView`);
6. the block row delegate (`BlockRow`).

The order is deliberate: the leaves prove registration and the `window`/`theme` API, the popups prove that
root-owned state can drive a child, and the delegate moves last with the API above already exercised by
the other steps.

## Verification

- `make livetest` on each commit: the same scenario count as `fdae8d0` (240 PASS plus the navigation
  scenario). Any scenario that starts failing and would need a baseline is a defect of this split.
- On the final head: `make lint`, `make test`, `make livetest`, `openspec validate --specs`, the archived
  change validation, and CI Linux and Windows.
- Diff checks: every `objectName` present before is present after; accessible names/roles and the focus
  ring are byte-identical; every `qsTr` string is unchanged.

## Delivered line counts

```text
main.qml                5,987 -> 1,979
BlockRow.qml                       775
Sidebar.qml                        427
SettingsPage.qml                   407
DumpDialog.qml                     390
DatePopup.qml                      303
FontDialog.qml                     290
TopBar.qml                         172
PageHeader.qml                     152
SearchPanel.qml                    143
ShortcutsHelpDialog.qml            140
WindowControlBase.qml              122
StatusOverlay.qml                  102
LinkMenu.qml                       100
BoardView.qml                       99
SlashMenu.qml                       96
BlockPicker.qml                     94
RenamePageDialog.qml                84
NewBoardDialog.qml                  77
ImportModeChooser.qml               72
DeletePageDialog.qml                67
ConfirmRestore.qml                  63
ConfirmReplace.qml                  63
PageMenu.qml                        63
QuietButtonBase.qml                 59
RemoteStrip.qml                     52
ThemedDialogBase.qml                39
Theme.qml                           31
QuietFieldBase.qml                  23
```

The three `FolderDialog`/`FileDialog` pickers stay in `main.qml`. Extracting them into a `FileChoosers`
component was tried and reverted: constructing the native dialogs in a child component shifted the
offscreen window's activation, and the keyboard-only steps (Ctrl+., Ctrl+K, the shortcut help) then lost
their keys. They are not part of the prescribed map, and `main.qml` is already under the ceiling without
them.
