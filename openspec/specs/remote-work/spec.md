# remote-work Specification

## Purpose
Records, for each journal day, whether it was worked remotely, in the office, or is unclassified — including
days still in the future, which are planned rather than done — and reports the remote and office shares per
calendar quarter, so a person can see the worked pattern and plan the rest of the quarter without keeping a
separate log.

## Requirements

### Requirement: A journal day carries a day mode

A journal day SHALL have one mode: unclassified, remote, or office. There SHALL be no separate planned and
done fields: the date interprets the one mode, so a future day's mode is planned and a past or today's day's
mode is done. A day with no mode SHALL be unclassified, which is not office: a written unclassified day
counts in a share's denominator and not its numerator, and statistics show it as unclassified. The mode
SHALL persist immediately and a manual marking SHALL NOT add an app undo step.

#### Scenario: Mark a day

- **WHEN** the user marks a journal day remote
- **THEN** the day is remote, the summary changes, and `Ctrl+Z` leaves the mode set

#### Scenario: Mark a day office

- **WHEN** the user marks a journal day office
- **THEN** the day is office, the summary changes, and `Ctrl+Z` leaves the mode set

#### Scenario: Unmark a day

- **WHEN** the user clears a marked day's mode, by clicking its active pill again or by cycling back to
  unclassified
- **THEN** the day is unclassified and the summary changes

#### Scenario: The date interprets the mode

- **WHEN** a future day is marked remote and that day arrives
- **THEN** before the day arrives the mode is planned and is not yet in the fact; on and after the day it
  counts as done until changed

#### Scenario: A named page is not a workday

- **WHEN** the user views a named page or a board
- **THEN** no day-mode control is offered

### Requirement: The mode is set from the journal and the day page

The journal's day heading and the day page's header SHALL each offer the same segmented Remote | Office
control, and both SHALL write the same day mode. The control SHALL be two pills: an inactive pill is muted
text with no box until hover or focus, and the active pill shows the accent background and border, bold
text, and a check whose space is always reserved, so a pill never grows when it becomes active. Each pill's
accessible name SHALL carry its state in words.

#### Scenario: From the journal heading

- **WHEN** the user marks a day remote beside its heading in the journal column
- **THEN** that day's mode is written and the Remote pill stays active

#### Scenario: From the day page

- **WHEN** the user opens a written day and marks it office in its header
- **THEN** the same day's mode is written and the journal heading shows Office active

#### Scenario: An empty day can be marked

- **WHEN** the user marks a day that has no blocks
- **THEN** the mode is stored, but the day does not count in the fact until it has a block

#### Scenario: Clicking the active pill clears the day

- **WHEN** the user clicks the already active pill on a marked day
- **THEN** the day returns to unclassified

### Requirement: Only written days count

The fact's denominator SHALL be journal days, up to today, that have at least one block whose content is not
whitespace. A day with no such block SHALL NOT count in the fact, even when it has a mode. A future day,
however much has been written ahead into it, SHALL NOT be in the fact until its date arrives.

#### Scenario: A written day counts

- **WHEN** a journal day up to today has a block with text
- **THEN** the day is part of its quarter's written count

#### Scenario: An empty day does not count

- **WHEN** a journal day has no blocks
- **THEN** it is not part of the written count

#### Scenario: A whitespace block does not count

- **WHEN** a journal day's only block is empty or whitespace
- **THEN** the day is not part of the written count

#### Scenario: A future written day is not in the fact yet

- **WHEN** tomorrow's day already has a block with text and is marked remote
- **THEN** today's fact for its quarter does not yet include it, and it enters the fact on its date

#### Scenario: Unclassified written days count as unclassified

- **WHEN** a quarter has one remote day and one written day with no mode
- **THEN** the written count is 2, the remote count is 1, the unclassified count is 1, and the percentage
  is `50.00%`

### Requirement: The remote share is per calendar quarter

The app SHALL compute, for each calendar quarter — January–March, April–June, July–September,
October–December — the written remote days, office days, and unclassified days up to today, beside the
written total. The percentage SHALL be remote divided by written, shown with two decimals. A quarter with
no written days up to today SHALL show no percentage and SHALL be omitted from the fact history.

#### Scenario: Quarter boundaries

- **WHEN** the dates fall on March 31, April 1, and December 31
- **THEN** the first two are Q1 and Q2, and the third is Q4 of its year

#### Scenario: Two decimals

- **WHEN** a quarter has 2 remote days out of 3 written days
- **THEN** the percentage is `66.67%`

#### Scenario: Unclassified written days are not remote

- **WHEN** a quarter has one remote day and two unclassified written days
- **THEN** the percentage is `33.33%`

#### Scenario: No written days

- **WHEN** a quarter has no written days up to today
- **THEN** the app shows that there is no data, not `0.00%`

### Requirement: The journal shows the current quarter

The journal column SHALL show the current quarter's label, remote count, written count, and two-decimal
percentage, with a proportional mini-bar of that fact. The strip SHALL be clickable to the statistics page.
Only when future planned days exist in the current quarter SHALL the strip add a muted planned segment:
`+12 remote planned`, `+3 office planned`, or both joined as `+12 remote planned · +3 office planned`,
counting the planned days of each mode. The strip SHALL update when a day is marked and SHALL NOT appear on
a page or a board.

#### Scenario: Current quarter

- **WHEN** the journal column is open in Q4 2026 with 3 remote days out of 5 written days
- **THEN** it shows `Q4 2026`, `3 of 5 written days`, and `60.00%`

#### Scenario: Marking updates the summary

- **WHEN** the user marks another written day remote while the journal is open
- **THEN** the counts and the percentage update without reopening the app

#### Scenario: Not on a page

- **WHEN** the user opens a named page or a board
- **THEN** the quarter summary is not shown

#### Scenario: Future planned days add a planned segment

- **WHEN** the current quarter has future days marked remote and none marked office
- **THEN** the strip shows the fact and `+N remote planned` for that count, and no segment when no future
  day in the quarter has a mode

### Requirement: Settings points to the statistics page

Settings SHALL show one current-quarter remote-work line and a `Remote work statistics` button, and SHALL
NOT list the quarter history as text: the history lives on the statistics page.

#### Scenario: Current quarter line

- **WHEN** Settings is open in a quarter with written days
- **THEN** the REMOTE WORK section shows the current quarter's label, percentage, and remote, office, and
  unclassified counts, and the button

#### Scenario: The button opens the statistics page

- **WHEN** the user activates `Remote work statistics` in Settings
- **THEN** the statistics page opens over the column

### Requirement: The current quarter has a forecast

For the quarter containing today, the app SHALL compute a forecast over the known days: every written day
up to today, plus every future day in the quarter that has a mode, each calendar date counted once however
much has been written into it ahead of time. The forecast SHALL give the known remote and office counts, the
planned remote and office counts still to come, and a percentage that is known remote divided by all known
days, shown with two decimals and labelled in the UI as the remote share of known days. It SHALL also give
the remaining unclassified days in the quarter, counted as calendar days from tomorrow to the quarter's end
with planned days taken out, assuming no weekdays, weekends, or holidays. Past quarters carry fact only.

#### Scenario: A written-ahead future day is counted once

- **WHEN** a future day in the current quarter has blocks written into it and is marked remote
- **THEN** the forecast's known remote count includes that date once, and the planned remote count includes
  it once

#### Scenario: Today is not counted twice

- **WHEN** today has a block with text and is marked remote
- **THEN** today is one known remote day in the forecast and one written remote day in the fact

#### Scenario: Remaining unclassified days are calendar days

- **WHEN** today is 10 days before the quarter's end and 3 future days in the quarter have a mode
- **THEN** the remaining unclassified count is 7 calendar days, labelled as counted as calendar days

#### Scenario: Forecast percent is over known days

- **WHEN** the known set has 3 remote days, 1 office day, and 1 written unclassified day up to today
- **THEN** the forecast percentage is `60.00%`, over the 5 known days

### Requirement: The next fourteen days can be planned

The app SHALL provide the 14 days from tomorrow, in date order, each with its current mode, as one named
query — the view SHALL NOT filter or assemble them. Each day on the statistics page SHALL carry the same
segmented Remote | Office control as a day heading, so a future day can be planned without opening it.

#### Scenario: Next days carry their mode

- **WHEN** tomorrow is marked office and the day after has no mode
- **THEN** the next-days list gives tomorrow as office and the day after as unclassified, in that order

#### Scenario: Planning from the statistics list

- **WHEN** the user marks a day in the next-days list remote, then another office
- **THEN** both modes are stored, the forecast's planned counts change, and no day page had to be opened

### Requirement: The statistics page shows the quarter picture

A non-modal statistics page SHALL open over the column, in Settings style, with the header `Remote work`.
It SHALL show the current quarter's hero — the large fact percentage, the remote, office, and unclassified
written counts, and a bar — then the forecast block, then the next fourteen days, then a quarters table with
each quarter's fact percentage, counts, and inline bar, the current quarter's row highlighted, newest
first, and a cumulative total over every fact quarter. A footnote SHALL say that only written days count
toward the fact. `Esc` SHALL close the page and return focus to where it came from.

#### Scenario: Quarters are newest first

- **WHEN** Q3 and Q4 of 2026 both have written days up to today
- **THEN** the quarters table lists Q4 before Q3, each with its counts and percentage

#### Scenario: A quarter with no data is omitted

- **WHEN** a quarter has no written days up to today
- **THEN** it is not in the quarters table

#### Scenario: Hero, forecast and quarters are shown

- **WHEN** the user opens the statistics page from the journal strip
- **THEN** the hero shows the current quarter's fact, the forecast block shows its planned and remaining
  counts labelled as such, and the footnote says only written days count toward the fact

#### Scenario: Cumulative total is shown

- **WHEN** two quarters have written days
- **THEN** the page shows one cumulative line with the summed remote and written counts and their
  two-decimal percentage

#### Scenario: Escape returns with focus restored

- **WHEN** the statistics page is open and the user presses `Esc`
- **THEN** the page closes and focus is back where it was before it opened

### Requirement: The keyboard cycles the day in view

`Ctrl+Shift+R` SHALL cycle the day in view — unclassified to remote to office to unclassified — where the
day in view is the day of the block that holds the caret, the day of the current block row in the journal
when no editor is focused, or the open day on a day page. A successful cycle SHALL announce the result in
the note line as `<date> remote`, `<date> office`, or `<date> unclassified`, with ` (planned)` added when
the date is in the future; marking a day with no text blocks SHALL add ` — will count once the day has
notes`. Where no day is in view (a board, a named page, Settings, the statistics page, or the search
results) it SHALL change no mode and SHALL say so in the note line, without showing the error pane. This
does not apply where the embedded board canvas holds keyboard focus and its web content takes the key, nor
while a modal dialog is open: in those cases the documented board-canvas limitation governs, no mode
changes, and the note line need not answer.

#### Scenario: From a block in the journal

- **WHEN** the caret is in a block and the user presses `Ctrl+Shift+R`
- **THEN** that block's day cycles to its next mode

#### Scenario: From a day page

- **WHEN** the user presses `Ctrl+Shift+R` while a day page is open
- **THEN** that day cycles to its next mode

#### Scenario: From the journal without an editor

- **WHEN** no editor is focused in the journal, the current block row belongs to a day, and the user
  presses `Ctrl+Shift+R`
- **THEN** that day cycles to its next mode

#### Scenario: Cycle announces the result

- **WHEN** the user cycles a future day to remote from its block
- **THEN** the note line announces `<date> remote (planned)`

#### Scenario: An empty day announces it will count once written

- **WHEN** the user cycles an unwritten future day to remote
- **THEN** the note line announces the remote planned result and that it will count once the day has notes

#### Scenario: Refusal in Settings

- **WHEN** Settings is open and the user presses `Ctrl+Shift+R`
- **THEN** the note line says no journal day is in view, and no day mode changes

#### Scenario: Refusal on the statistics page

- **WHEN** the statistics page is open and the user presses `Ctrl+Shift+R`
- **THEN** the note line says no journal day is in view, and no day mode changes

#### Scenario: From a board

- **WHEN** the canvas has focus and the user presses `Ctrl+Shift+R`
- **THEN** no day mode changes
