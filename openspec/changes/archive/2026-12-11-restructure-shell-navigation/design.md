# Design

## Context

See proposal.md for motivation. The shell mostly lives in `lognotes-qt/qml/main.qml`: the top bar and its
`barButtons` Row plus `…` overflow Popup (`main.qml:2065`), the sidebar `Flickable` whose single Column
is empty-hint, Favourites, Recent (`main.qml:2305`), and — for named pages — a title/star/menu living
inside the first `page-header` delegate row of the scrolling column (`main.qml:2744`). The board view
is a bare `WebEngineView` anchored under the top bar with no header (`main.qml:3513`). The bridge adds
one read-only `page_name` property derived from the current snapshot; the store and schema do not change.

## Goals / Non-Goals

**Goals:**

- One shared named-page header above the content in outline and board views, driven by
  `journal.page_name`, `journal.page_favourite`, and `journal.view`.
- Sidebar restructured as pinned navigation, scrolling collections, pinned theme footer, without
  changing any command's behaviour, dialog, or shortcut.
- Top bar reduced to wordmark, sidebar toggle, search, and window controls.

**Non-Goals:**

- No new commands, shortcuts, or settings; `Ctrl+B` stays editor-scoped as today.
- Journal-day pages and the journal column keep their in-column date headings and Remote toggles.
- No board-header redesign inside the web canvas; Excalidraw's own toolbar is untouched.

## Decisions

### The shared header is one QML item, visible for named pages only

A header item anchored under the top bar (left edge following the sidebar, as the column and canvas
already do) contains, left to right: the title (`objectName: "pageHeading"`, bound to
`journal.page_name`), the favourite star and page `…` menu (the existing page-menu Popup content,
lifted out of the delegate), a right-aligned Outline/Board segment, and the add-block button shown
only in board view. It is visible exactly when a named page is in view: `journal.view` is `page` or
`board`, `journal.page_name` is non-empty and not a date, and settings are closed. The column and
canvas hang from the header when it is visible and keep their existing anchors otherwise.

The header reads its name from the read-only `journal.page_name` bridge property, derived from the
snapshot's `Mode`. `root.activePage` and the delegate side effect cannot supply a reliable title:
board snapshots have no rows, and a canvas rename does not update QML state. The bridge property
works for every entry path and changes only after the snapshot accepts a rename. The named page's
in-column `page-header` row therefore collapses to height 0 and keeps no side effect.

### The Outline/Board switch is two buttons, not a toggle pill

Two `QuietButton`s (`outlineButton`, `boardButton` — the existing name stays on the Board side) with
`variant: "active"` on the current view. Clicking the active side is a no-op; clicking the other calls
the same `journal.open_board` / `journal.show_outline` the old toggle called. A segmented control
component was considered and rejected: the codebase has no segmented control, and two quiet buttons
match every other button in the window.

### The sidebar is three stacked zones, only the middle scrolls

The sidebar Rectangle becomes: a pinned navigation Column (Journal, New board, Go to date, Settings —
full-width `QuietButton`s carrying today's `variant`/visibility logic), a divider rule, the existing
`Flickable` collections (empty hint, Favourites, Recent) filling the space between, and a pinned
footer holding the theme button. The destinations keep today's active logic (`journal.view`,
`root.settingsOpen`). The overflow Popup and its two items are deleted; those items' handlers move
verbatim into the navigation buttons.

### The top bar regroups around what remains

The sidebar toggle moves to the left of the wordmark (icon and `sidebarOpen` flip unchanged); the
search box's right anchor moves from `barButtons.left` to the window controls (or the bar's right edge
without custom chrome). Drag/double-click/system-menu behaviour comes from the Qt client-area hints,
not from the removed buttons, so it is unaffected.

## Risks / Trade-offs

- [Fixed header consumes vertical space on short windows and the canvas shrinks] → Header is one
  28–32px row; the canvas already floats with 12px margins, so the loss is small and bounded.
- [Title no longer scrolls away on long outlines — a visible behaviour change] → Accepted under the
  shared-header decision; the page name staying in view is the point.
- [Segmented switch with two buttons may read as two toggles] → Active variant marks the current view,
  and the labels are the two views' names; livetest screenshots (`make livetest`) are the check.
- [Interaction with the in-flight Excalidraw change (task 7.2 packaging still open)] → This change
  applies after it lands; until then its board is still built by that change's tasks, and only the
  header anchors touch the canvas area.

## Migration Plan

No data migration. Land as one QML change plus one read-only bridge property, with livetest updates;
revert is a plain revert (no schema or stored state changed). Verify with `make lint`, `make test`,
and `make livetest`, checking the board-picker, rename-from-canvas, and sidebar hide/show scenarios by
screenshot.

## Open Questions

- Should `Ctrl+B` become a window-level shortcut so navigation can be recalled from the board and
  Settings views too? Deferred: the top-left toggle is always visible, so nothing is unreachable;
  promoting it risks colliding with the editor's `Ctrl+B` handling and can be its own change.
