# Spec Delta

## REMOVED Requirements

### Requirement: The top bar keeps the search and the primary commands

**Reason**: The primary commands no longer live in the bar. Journal, New board, Go to date, and
Settings are sidebar destinations (`sidebar-navigation`), the board's add-block command is in the
page header (`whiteboard-canvas`), and the overflow menu that held the commands that no longer fit
is gone.

**Migration**: Use the sidebar's pinned destinations for Journal, creating a board, opening a date,
and Settings; use the page header's add-block command while a board is open. The dialogs, pickers,
and keyboard paths (`Ctrl+K`, `Ctrl+Shift+S`) are unchanged.

## ADDED Requirements

### Requirement: The top bar holds search and chrome only

The top bar SHALL hold the wordmark, the sidebar toggle, the search field, and — on Windows — the
window controls, and no other commands. The search field SHALL extend from the wordmark to the
window controls, and the window controls SHALL NOT push it below the width its placeholder needs at
the default window size.

#### Scenario: Search reaches the window controls

- **WHEN** the window is open at any size
- **THEN** the search field runs from beside the wordmark to the window controls, with no command
  buttons between it and them

#### Scenario: Search keeps its placeholder

- **WHEN** the window is at its default size
- **THEN** the search field shows its full placeholder without clipping
