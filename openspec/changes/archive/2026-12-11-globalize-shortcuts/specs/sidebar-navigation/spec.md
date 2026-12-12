# sidebar-navigation Specification

## Purpose

Makes the sidebar the shell's navigation home: the primary destinations and the theme control stay
pinned and reachable above and below the scrolling Favourites and Recent collections, and the whole
panel can be hidden for focus and brought back.

## MODIFIED Requirements

### Requirement: The sidebar collapses and returns

The sidebar SHALL be hideable and returnable from the top bar's toggle beside the wordmark and, from
anywhere in the window, with `Ctrl+B` — except while a modal dialog is open, and except where the
embedded board canvas holds keyboard focus and its web content takes the key (the documented
board-canvas limitation governs there); hiding it SHALL give the content the full width. `Ctrl+B`
SHALL NOT mean bold: bold is typed `**` in plain text.

#### Scenario: Hide and show with Ctrl+B

- **WHEN** the user presses `Ctrl+B` in a block editor or with focus elsewhere in the window
- **THEN** the sidebar disappears, and pressing it again brings it back in place

#### Scenario: Hide and show with the toggle

- **WHEN** the user activates the top bar's sidebar toggle
- **THEN** the sidebar disappears, and activating it again brings it back
