# Proposal

## Why

The top bar accumulated every kind of command — global destinations, app preferences, and actions on the
current page or board — until it ran out of width and grew an overflow menu, while the sidebar held only
Favourites and Recent. Commands should live with the object they act on: global destinations in the
sidebar, current-page actions in the page's own header, and the top bar keeping only search and window
chrome. A board today has no header at all, so its name, star, and rename/delete are unreachable from the
canvas even though a board is a named page.

## What Changes

- **BREAKING** The top bar loses its command row (Journal, Board/Outline, Block +, Settings, theme). It
  keeps the wordmark, the sidebar toggle (moved to the left, beside the wordmark), the search field —
  now stretching to the window controls — and the window controls on Windows. The `…` overflow menu is
  removed.
- The sidebar becomes the navigation home, in pinned sections outside the scrolling lists: primary
  destinations first (Journal, New board, Go to date, Settings, each keeping its active state), then
  Favourites, then Recent, with the theme toggle pinned as a footer utility. New board and Go to date are
  promoted from the overflow menu to first-class destinations; their dialogs and behaviour are unchanged.
  The sidebar still collapses and returns via the top-left toggle (and `Ctrl+B` in the block editor).
- **BREAKING** A named page gets one shared header above its content in both views — title, favourite
  star, rename/delete menu, an Outline/Board view switch, and (only in board view) add-block. The
  outline's in-column title row is replaced by this header, so the title no longer scrolls away and is
  identical on the canvas. Journal-day pages and the journal column keep their in-column date headings
  and Remote toggles unchanged.
- Board/Outline becomes a segmented view switch in the page header acting on the current page; Block +
  moves there too, reversing the current `window-chrome` requirement that it stay in the bar. Renaming
  or deleting a board becomes available from the canvas header, and a rename keeps the canvas open under
  the new name.
- Keyboard paths are unchanged: `Ctrl+K` search, `Ctrl+B` sidebar, `Ctrl+Shift+S` date picker,
  `Ctrl+Shift+R` remote. No store schema, command, or dialog behaviour changes; `objectName`s are kept
  where they exist so existing livetest drivers keep working, with visibility assertions updated.

## Capabilities

### New Capabilities

- `sidebar-navigation`: the sidebar as the shell's navigation home — pinned primary destinations above
  the scrolling Favourites/Recent collections, the theme utility pinned at the foot, and collapse/return
  behaviour for the whole panel.

### Modified Capabilities

- `window-chrome`: the top bar keeps the search field, the sidebar toggle, and the window controls;
  the primary-commands requirement is replaced and the overflow-menu and add-card-in-the-bar scenarios
  are removed because those commands move to the sidebar and the page header.
- `page-lifecycle`: a named page's header is a fixed header above the content, the same in outline and
  board views, offering the title, star, and rename/delete in both; a board is renamed/deleted from its
  canvas header like any named page.
- `whiteboard-canvas`: opening a board shows the shared page header — the page's name, the Outline/Board
  switch back to the outline, and add-block — above the canvas.

## Impact

- `lognotes-qt/qml/main.qml`: the top bar, sidebar, shared page header, and content anchors are
  reorganized around where each command acts.
- `lognotes-qt/src/journal.rs`: one read-only `page_name` property supplies the named page or board
  to the shell.
- `lognotes-qt/src/livetest.rs`: scenarios cover the new command locations, board header actions, and
  pinned sidebar zones.
- `lognotes-qt/SPEC.md` and `README.md`: shell placement is documented.
- No store or schema changes.
- Assumes the in-flight `replace-whiteboard-with-excalidraw` change lands first (its task 7.2 is the
  only open one); this change's board-header work builds on the Excalidraw canvas it leaves behind.
  Deltas are written against the current main specs.
