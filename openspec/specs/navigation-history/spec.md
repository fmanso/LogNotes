# navigation-history Specification

## Purpose
Keeps the places the column has shown during this session, so Back returns to the previous spot with its
caret and Forward reopens it, without writing history to the store or to app undo.

## Requirements

### Requirement: History is session state with a fixed cap

The window SHALL keep a back stack and a forward stack of column destinations for the life of the
process. Each stack SHALL hold at most 50 entries and drop the oldest. History SHALL NOT be written to
the store or to settings, SHALL NOT be part of app undo, and SHALL start empty on every launch.

#### Scenario: The oldest entry falls off at the cap

- **WHEN** more than 50 destinations have been visited
- **THEN** each stack keeps the newest 50 and the oldest entry is gone

#### Scenario: A new launch starts empty

- **WHEN** the window opens after a restart
- **THEN** Back and Forward have no entries and do nothing

### Requirement: An entry restores its destination and caret

An entry SHALL name the destination - the journal, a page in its outline or board view, a day page, or
the full search results with their query - and SHALL remember the caret's block by stable block id, its
text offset when an editor was active, and, when the destination is the journal, the loaded days and the
first visible row.

#### Scenario: Back returns to the origin block

- **WHEN** the caret is in block A on page P, a `[[link]]` opens page Q, and the user goes back
- **THEN** page P returns with the caret in block A at the offset it had

#### Scenario: A chain walks back and forward

- **WHEN** the user goes A, then B, then C, and presses Back twice and Forward twice
- **THEN** the column shows B, then A, then B, then C, in that order

### Requirement: A destination change is the only history step

A navigation to a different destination SHALL push the current view on the back stack and SHALL clear
the forward stack. Opening a page, a day, or a board from a link, the sidebar, the search field, the date
picker, a board card, or a step into the full search results SHALL count. Back with no back entry and
Forward with no forward entry SHALL be no-ops that keep focus and text where they were.

#### Scenario: A new navigation clears Forward

- **WHEN** the user goes back from B to A and then opens another destination
- **THEN** Forward is empty and pressing it leaves the view unchanged

#### Scenario: Back at the origin is a no-op

- **WHEN** the back stack is empty, the caret is in a block, and the user presses Back
- **THEN** the view, focus, and the block's text are unchanged

### Requirement: Layers over the view are not history steps

Editing, folding, indenting, a theme change, the sidebar toggle, opening or closing Settings, and the
shortcuts help SHALL NOT push an entry. Switching one page between Outline and Board SHALL NOT push an
entry either; it SHALL update that page's remembered view so a later Back leaves the page for the
destination that came before it.

#### Scenario: Outline to Board creates no entry

- **WHEN** the user arrives at page P, switches its outline to the board, and presses Back
- **THEN** the column goes to the destination before P, not to P's outline

### Requirement: Leaving a destination writes before the view changes

Leaving a destination SHALL write pending editor text, debounce included, before the view changes.
Leaving a board SHALL let the canvas's debounced document save drain before the canvas is destroyed.

#### Scenario: Unsaved text survives Back then Forward

- **WHEN** the user types in a block and goes back before the debounce writes, then goes forward
- **THEN** the block shows and stores the typed text

#### Scenario: A canvas change survives Back then Forward

- **WHEN** the user changes a board, leaves it, goes back to the board, and goes forward again
- **THEN** the reopened canvas still has the change

### Requirement: Returning restores the caret or falls back

On return the caret SHALL land on the entry's block, resolved by block id against the new snapshot at
the stored offset; when that block is gone or hidden by a folded parent it SHALL land on the first
editable block of the same view. A search hit or a board card SHALL still land in its block, and that
arrival is the step Back undoes. Full search results SHALL restore their query without inventing a block
caret.

#### Scenario: A deleted block lands on the first editable block

- **WHEN** the remembered block has been deleted before the user returns to its page
- **THEN** the page opens with the caret in its first editable block

#### Scenario: A folded block lands on the first editable block

- **WHEN** the remembered block is hidden by a folded parent before the user returns to its page
- **THEN** the page opens with the caret in its first editable block

#### Scenario: Search results round trip

- **WHEN** the user opens the full results, leaves, and goes back
- **THEN** the results column returns for the same query and has no block caret

### Requirement: A board card opens its block as a history step

Opening a block from a board card SHALL leave the board, land the caret in the block it names, and
record the board as the previous destination.

#### Scenario: From a card back to the board

- **WHEN** the user opens a block card and then goes back
- **THEN** the same board reopens on its canvas
