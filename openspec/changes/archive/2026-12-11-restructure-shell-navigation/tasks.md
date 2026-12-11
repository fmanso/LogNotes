# Tasks

## 1. Sidebar navigation

- [ ] 1.1 Confirm the prerequisite landed: `openspec list --json` no longer shows
  `replace-whiteboard-with-excalidraw` as in-progress, so the canvas this change anchors to is final.
- [x] 1.2 Restructure the sidebar into pinned navigation (Journal, New board, Go to date, Settings,
  full-width, today's active variants and handlers moved verbatim), a divider, the scrolling
  Favourites/Recent Flickable between them, and a pinned theme footer; keep every existing
  `objectName`. Verify `make livetest` still passes the journal/settings/theme click scenarios by
  name.
- [x] 1.3 Re-point the livetest overflow-menu steps at the sidebar destinations (New board dialog and
  Go to date picker from `newBoardButton`/`dateButton` in the sidebar) and add a check that the
  destinations and theme stay visible while the collections scroll; verify the new PASS lines appear
  in the livetest log.

## 2. Shared page header

- [x] 2.1 Add the shared header item (title `pageHeading` bound to `journal.page_name`, favourite star,
  page `…` menu lifted from the delegate, Outline/Board segment, board-only add-block) visible only
  for named pages in `page`/`board` views, and re-anchor the column and canvas below it when visible,
  keeping today's anchors for journal, day pages, search results, and settings. Verify by screenshot
  in `make livetest` that a board shows its name in the header above the canvas.
- [x] 2.2 Collapse the named page's in-column `page-header` row to height 0 (title/star/menu
  suppressed) with no side effect. Verify pages reached via a search block hit, a "from …" source
  jump, and a canvas card click still show the right header title and sidebar active row in
  `make livetest`.
- [x] 2.3 Add livetest coverage for starring and renaming a board from its canvas header (rename
  keeps the canvas open under the new name), citing the `page-lifecycle` and `whiteboard-canvas`
  scenarios; verify the new PASS lines and the board screenshot.

## 3. Top bar regroup and shell docs

- [x] 3.1 Move the sidebar toggle left beside the wordmark, widen the search field to the window
  controls, and delete the `barButtons` Row, `overflowButton`, and overflow Popup. Verify the
  `window-chrome` search-placeholder scenario passes at the default window size in `make livetest`.
- [x] 3.2 Update remaining livetest strings that cite the old placement (add-card-in-the-bar check,
  shell comments) to name the page header and sidebar homes; verify no livetest reference to
  `overflowButton` remains and the board-picker PASS line still passes.
- [x] 3.3 Update the shell paragraph in `lognotes-qt/SPEC.md` ("The bar and the sidebar are the
  shell") and the shell bullet in `README.md` to describe the new placement; verify by grep that
  neither still describes Journal/Settings/theme as top-bar buttons.

## 4. Final verification

- [ ] 4.1 Run `make lint`, `make test`, and `make livetest`; verify all PASS, and inspect the
  livetest screenshots for the pinned sidebar zones, the shared header in both views, and the board
  with the sidebar hidden via `Ctrl+B`.

## Workflow follow-up

- Archive the change after the project's review requirements are satisfied.
- Verify the archived result, including that `sidebar-navigation` joins the main specs and the
  `window-chrome` top-bar requirement reads as the delta.
