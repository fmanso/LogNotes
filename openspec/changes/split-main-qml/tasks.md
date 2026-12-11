# Tasks

## 1. OpenSpec

- [ ] 1.1 Create the `split-main-qml` change with a proposal that states the empty behavior delta and a
  design whose first section is the file map with measured line counts.
- [ ] 1.2 Run `openspec validate split-main-qml --strict` and fix every finding before moving code.

## 2. Leaves

- [ ] 2.1 Move the theme table to `Theme.qml` and instantiate it in the root with `id: theme`, keeping
  every `theme.*` reference unchanged.
- [ ] 2.2 Move `QuietButton`, `WindowControl`, `ThemedDialog` and `QuietField` to component files and keep
  one-line inline adapters in the root so their call sites do not change.
- [ ] 2.3 Register every new file in `build.rs`; build and run the full live test.

## 3. Popups and menus

- [ ] 3.1 Move the slash menu, the link completion menu (including `+N more`), the page menu and the search
  preview to component files. Keep the slash, link, search and page-action state on the root.
- [ ] 3.2 Run the full live test.

## 4. Dialogs and Settings

- [ ] 4.1 Move the date picker, dump dialog, Settings page, font dialog, rename/delete dialogs,
  new-board and import-mode dialogs, restore/export confirmations, block picker, shortcut help, and the
  error/note overlays.
- [ ] 4.2 Keep the pending export/import/restore state and the dump state on the root; move only each
  dialog's own working state and font/dump models with it.
- [ ] 4.3 Run the full live test.

## 5. Shell

- [ ] 5.1 Move the top bar (with search and Windows controls), the sidebar (pinned controls, Favourites,
  Recent, Back/Forward, theme), the page header (star, page menu trigger, Outline/Board switch) and the
  remote strip.
- [ ] 5.2 Keep `sidebarOpen`, history stacks, search state and settings-open on the root; expose the
  search field and box through aliases so the root's bindings do not change shape.
- [ ] 5.3 Run the full live test.

## 6. Board

- [ ] 6.1 Move the `WebEngineView` and its `WebChannel` bridge to `BoardView.qml`, along with the
  document/theme/block-map pushes and the card-open connection.
- [ ] 6.2 Keep exactly one root object; the board view is a child. The block picker keeps its state and
  calls the board through the window.
- [ ] 6.3 Run the full live test.

## 7. Block row delegate

- [ ] 7.1 Move the column delegate to `BlockRow.qml` with `window`, `theme`, `journal`, `rowWidth`, and the
  exposed row properties the root already reads; expose the editor as `blockEditor`.
- [ ] 7.2 Keep the per-row debounce, unsaved map, slash/link anchors, fold, marker, scheduled chip,
  agenda/reference/result rows and diagram in the delegate.
- [ ] 7.3 Run the full live test.

## 8. Docs and verification

- [ ] 8.1 Update `lognotes-qt/SPEC.md` with the file map and ownership rule; no behavior is claimed.
- [ ] 8.2 Run `make lint`, `make test`, `make livetest` (including the navigation scenario),
  `openspec validate --specs`, the change validation, and CI Linux and Windows.
- [ ] 8.3 Archive the change with `--skip-specs` (no capability delta) and confirm the archived
  validation.
