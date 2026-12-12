# remote-work Specification

## Purpose
Records which written journal days were worked remotely and reports their share per calendar quarter, so a
person can see the remote-work pattern without keeping a separate log.

## Requirements

### Requirement: A journal day carries a remote flag

A journal day SHALL have a binary remote flag. A day without the flag SHALL be treated as not remote. The
flag SHALL persist immediately and SHALL NOT add an app undo step.

#### Scenario: Mark a day

- **WHEN** the user checks `Remote` on a journal day
- **THEN** the day is remote, the summary changes, and `Ctrl+Z` leaves the flag set

#### Scenario: Unmark a day

- **WHEN** the user unchecks `Remote` on a remote day
- **THEN** the day is not remote and the summary changes

#### Scenario: A named page is not a workday

- **WHEN** the user views a named page or a board
- **THEN** no remote control is offered

### Requirement: The flag is set from the journal and the day page

The journal's day heading and the day page's header SHALL each offer the remote control. Both SHALL write the
same day flag.

#### Scenario: From the journal heading

- **WHEN** the user checks `Remote` beside a day in the journal column
- **THEN** that day's flag is written and the checkbox stays checked

#### Scenario: From the day page

- **WHEN** the user opens a written day and checks `Remote` in its header
- **THEN** the same day's flag is written and the journal heading shows it checked

#### Scenario: An empty day can be marked

- **WHEN** the user marks a day that has no blocks
- **THEN** the flag is stored, but the day does not count in the percentage until it has a block

### Requirement: Only written days count

The percentage denominator SHALL be journal days that have at least one block whose content is not
whitespace. A day with no such block SHALL NOT count, even when it is marked remote.

#### Scenario: A written day counts

- **WHEN** a journal day has a block with text
- **THEN** the day is part of its quarter's written count

#### Scenario: An empty day does not count

- **WHEN** a journal day has no blocks
- **THEN** it is not part of the written count

#### Scenario: A whitespace block does not count

- **WHEN** a journal day's only block is empty or whitespace
- **THEN** the day is not part of the written count

### Requirement: The remote share is per calendar quarter

The app SHALL compute remote written days divided by written days for each calendar quarter: January–March,
April–June, July–September, October–December. The percentage SHALL be shown with two decimals. A quarter
with no written days SHALL show no percentage.

#### Scenario: Quarter boundaries

- **WHEN** the dates fall on March 31, April 1, and December 31
- **THEN** the first two are Q1 and Q2, and the third is Q4 of its year

#### Scenario: Two decimals

- **WHEN** a quarter has 2 remote days out of 3 written days
- **THEN** the percentage is `66.67%`

#### Scenario: Unmarked written days are not remote

- **WHEN** a quarter has one remote day and two unmarked written days
- **THEN** the percentage is `33.33%`

#### Scenario: No written days

- **WHEN** a quarter has no written days
- **THEN** the app shows that there is no data, not `0.00%`

### Requirement: The journal shows the current quarter

The journal column SHALL show the current quarter's label, remote count, written count, and two-decimal
percentage. It SHALL update when a day is marked and SHALL NOT appear on a page or a board.

#### Scenario: Current quarter

- **WHEN** the journal column is open in Q4 2026 with 3 remote days out of 5 written days
- **THEN** it shows `Q4 2026`, `3 of 5 written days`, and `60.00%`

#### Scenario: Marking updates the summary

- **WHEN** the user marks another written day remote while the journal is open
- **THEN** the counts and the percentage update without reopening the app

#### Scenario: Not on a page

- **WHEN** the user opens a named page or a board
- **THEN** the quarter summary is not shown

### Requirement: Settings lists the quarter history

Settings SHALL list every quarter that has written days, newest first, with the remote count, the written
count, and the two-decimal percentage. The list SHALL update when the graph changes.

#### Scenario: Quarter history

- **WHEN** Q3 and Q4 of 2026 both have written days
- **THEN** Settings lists both, newest first, each with its counts and percentage

#### Scenario: A quarter with no data is omitted

- **WHEN** a quarter has no written days
- **THEN** it is not listed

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
