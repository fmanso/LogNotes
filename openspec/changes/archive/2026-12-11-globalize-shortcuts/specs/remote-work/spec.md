# remote-work Specification

## Purpose

Records which written journal days were worked remotely and reports their share per calendar quarter, so a
person can see the remote-work pattern without keeping a separate log.

## MODIFIED Requirements

### Requirement: The keyboard toggles the day in view

`Ctrl+Shift+R` SHALL toggle the day in view: the day of the block that holds the caret, the day of
the current block row in the journal when no editor is focused, or the open day on a day page.
Where no day is in view (a board, a named page, Settings, or the search results) it SHALL change no
flag and SHALL say so in the note line, without showing the error pane. This does not apply where
the embedded board canvas holds keyboard focus and its web content takes the key, nor while a modal
dialog is open: in those cases the documented board-canvas limitation governs, no flag changes, and
the note line need not answer.

#### Scenario: From a block in the journal

- **WHEN** the caret is in a block and the user presses `Ctrl+Shift+R`
- **THEN** that block's day is toggled

#### Scenario: From a day page

- **WHEN** the user presses `Ctrl+Shift+R` while a day page is open
- **THEN** that day is toggled

#### Scenario: From the journal without an editor

- **WHEN** no editor is focused in the journal, the current block row belongs to a day, and the user
  presses `Ctrl+Shift+R`
- **THEN** that day is toggled

#### Scenario: Refusal in Settings

- **WHEN** Settings is open and the user presses `Ctrl+Shift+R`
- **THEN** the note line says no journal day is in view, and no day flag changes

#### Scenario: From a board

- **WHEN** the canvas has focus and the user presses `Ctrl+Shift+R`
- **THEN** no day flag changes
