# remote-work Specification

## Purpose
Records, for each journal day, whether it was worked remotely or in the office — the office by default when
no remote mode is saved — including days still in the future, which are planned rather than done — and reports
the remote and office shares per calendar quarter, so a person can see the worked pattern and plan the rest of
the quarter without keeping a separate log.

## Requirements

### Requirement: A journal day carries a day mode

A journal day SHALL have a saved mode: remote, office, or no saved mode. Its effective mode SHALL be
office unless a saved remote mode exists, so a day with no saved mode counts as office: it counts in a
share's denominator and, as office, in statistics beside the explicitly marked office days. The journal
SHALL write only remote or no saved mode; explicit office SHALL come from the statistics calendar, whose
day toggle writes the contrary of the effective mode, and from data saved before this control changed.
There SHALL be no separate planned and done fields: the date interprets the saved mode. The saved mode
SHALL persist immediately and a manual marking SHALL NOT add an app undo step.

#### Scenario: Mark a day remote

- **WHEN** the user turns a journal day's Remote switch on
- **THEN** the day is remote, the summary changes, and `Ctrl+Z` leaves the mode set

#### Scenario: Turn a day back to office

- **WHEN** the user turns the switch off on a remote day
- **THEN** the day has no saved mode, counts as office, the summary changes, and `Ctrl+Z` leaves the
  mode cleared

#### Scenario: Toggle a day

- **WHEN** the user toggles a day's mode, by the switch or by the keyboard toggle
- **THEN** a saved remote day clears to no saved mode, and a day with no saved mode or a saved office day
  becomes remote, and the summary changes

#### Scenario: The date interprets the mode

- **WHEN** a future day is marked remote and that day arrives
- **THEN** before the day arrives the mode is planned and is not yet in the fact; on and after the day it
  counts as done until changed

#### Scenario: A named page is not a workday

- **WHEN** the user views a named page or a board
- **THEN** no day-mode control is offered

### Requirement: The mode is set from the journal and the day page

The journal's day heading and the day page's header SHALL each offer the same single Remote switch, and
both SHALL write the same saved mode. Office SHALL be assumed and SHALL have no day-mode control in the
journal: the switch is off when the saved mode is not remote, and turning it off SHALL clear the saved
mode rather than write office. Turning it on SHALL save remote. A press SHALL always flip the day:
there SHALL be no state in which the switch is drawn and does nothing.

The switch SHALL be one checkable control whose checked state is the effective remote mode, captioned
`Remote` in every state, with a track and a thumb whose on and off positions differ without relying on
colour: the on track is filled with the accent and its thumb sits at the right end with a bold caption,
the off track is outlined and its thumb sits at the left end with a muted caption. Its geometry SHALL NOT
change with its state, so the date text never reflows. It SHALL keep the focus ring, Tab focus, and
Space/Enter activation every other custom control has, and SHALL be checkable, reporting a switch role
where the Qt build has one and the closest checkable role where it does not, with the name
`Remote, <long date>` and `, planned` on a future day. The state SHALL be reported through its checked
state, not its name. A flip SHALL be announced to assistive technology as `<long date> remote` or
`<long date> office`, with `, planned` on a future day, so a build without the switch role hears the same
announcement. After a flip the keyboard focus SHALL remain on that date's switch.

The control SHALL show nothing about whether the day has notes: a day with no text blocks looks and reads
as a written day does, and the notes rule is spoken only after a flip, in the note line.

#### Scenario: From the journal heading

- **WHEN** the user turns the switch on beside a day's heading in the journal column
- **THEN** that day's mode is written as remote, the switch stays on, and the summary changes

#### Scenario: From the day page

- **WHEN** the user opens a written day and turns its switch off in the header
- **THEN** the same day is cleared to office and the journal heading shows the switch off

#### Scenario: No Office control is offered in the journal

- **WHEN** the user looks at a day heading or a day page header
- **THEN** the only day-mode control is the Remote switch, with no Office pill, caption or segmented pair,
  while the statistics page's calendar keeps its own legend and cell names that speak of office

#### Scenario: The switch never moves

- **WHEN** the switch is flipped, hovered, focused, or shows a planned day
- **THEN** the track and thumb keep the same geometry and the date text does not reflow

#### Scenario: An empty day can be marked

- **WHEN** the user turns the switch on for a day that has no blocks
- **THEN** the mode is stored, the day does not count in the fact until it has a block, and the switch
  looks exactly as it does on a written day

#### Scenario: A day saved as office before reads as off

- **WHEN** a day already carries a saved office mode
- **THEN** its switch is off, and turning it on writes remote

#### Scenario: One press flips the day

- **WHEN** the user presses the switch by pointer, Space or Enter
- **THEN** a remote day becomes office, any other day becomes remote, and the journal heading, the day
  page header and the calendar cell for that day all show the same mode

#### Scenario: A flip is spoken and focus stays

- **WHEN** the switch is flipped by keyboard or pointer
- **THEN** the result is announced once to assistive technology, and focus is still on that date's
  switch afterwards

#### Scenario: A future day page says planned

- **WHEN** a future day's switch is on and its page is open
- **THEN** the header shows `· planned` after the date, the announcement includes planned, and the day is
  not yet in the fact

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

#### Scenario: Written days without a mode count as office

- **WHEN** a quarter has one remote day and one written day with no saved mode
- **THEN** the written count is 2, the remote count is 1, the office count is 1, and the percentage is
  `50.00%`

### Requirement: The remote share is per calendar quarter

The app SHALL compute, for each calendar quarter — January–March, April–June, July–September,
October–December — the written remote days and office days up to today, beside the written total: a written
day with no saved mode counts as office, so remote plus office is the written total. The percentage SHALL be
remote divided by written, shown with two decimals. A quarter with no written days up to today SHALL show no
percentage and SHALL be omitted from the fact history.

#### Scenario: Quarter boundaries

- **WHEN** the dates fall on March 31, April 1, and December 31
- **THEN** the first two are Q1 and Q2, and the third is Q4 of its year

#### Scenario: Two decimals

- **WHEN** a quarter has 2 remote days out of 3 written days
- **THEN** the percentage is `66.67%`

#### Scenario: Written days without a mode are not remote

- **WHEN** a quarter has one remote day and two written days with no saved mode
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
  day in the quarter has a saved mode

### Requirement: Settings points to the statistics page

Settings SHALL show one current-quarter remote-work line and a `Remote work statistics` button, and SHALL
NOT list the quarter history as text: the history lives on the statistics page.

#### Scenario: Current quarter line

- **WHEN** Settings is open in a quarter with written days
- **THEN** the REMOTE WORK section shows the current quarter's label, percentage, and remote and office
  counts, and the button

#### Scenario: The button opens the statistics page

- **WHEN** the user activates `Remote work statistics` in Settings
- **THEN** the statistics page opens over the column

### Requirement: The current quarter has a forecast

For the quarter containing today, the app SHALL compute a forecast over the known days: every written day
up to today, plus every future day in the quarter that has a saved mode, each calendar date counted once
however much has been written into it ahead of time. The forecast's office count SHALL be the explicitly
known office days plus the written days up to today with no saved mode (their effective office), so known
remote plus office is the known total; `plannedOffice` SHALL count only future days explicitly saved as
office, and `unmarked_remaining` SHALL count only future days with no saved mode. The forecast SHALL give
the known remote and office counts, the planned remote and office counts still to come, and a percentage
that is known remote divided by all known days, shown with two decimals and labelled in the UI as the remote
share of known days. It SHALL also give the remaining unmarked days in the quarter, counted as calendar
days from tomorrow to the quarter's end with planned days taken out, assuming no weekdays, weekends, or
holidays. Past quarters carry fact only.

#### Scenario: A written-ahead future day is counted once

- **WHEN** a future day in the current quarter has blocks written into it and is marked remote
- **THEN** the forecast's known remote count includes that date once, and the planned remote count includes
  it once

#### Scenario: Today is not counted twice

- **WHEN** today has a block with text and is marked remote
- **THEN** today is one known remote day in the forecast and one written remote day in the fact

#### Scenario: Remaining unmarked days are calendar days

- **WHEN** today is 10 days before the quarter's end and 3 future days in the quarter have a saved mode
- **THEN** the remaining unmarked count is 7 calendar days, labelled as counted as calendar days

#### Scenario: Forecast percent is over known days

- **WHEN** the known set has 3 remote days, 1 explicitly office day, and 1 written day up to today with no
  saved mode
- **THEN** the forecast office count is 2, the known count is 5, and the forecast percentage is `60.00%`,
  over the 5 known days

#### Scenario: A future day without a mode is office by default but unmarked

- **WHEN** a future day in the current quarter has no saved mode
- **THEN** its effective mode is office, but it does not add to `known`, to `plannedOffice`, or to the
  planned segment of the journal strip until it is explicitly marked

### Requirement: The quarter calendar data is one core query

The app SHALL compute one core query for the calendar quarter `quarter_offset` quarters from the
quarter containing a validated `today`: the result SHALL echo that today, the shown year and quarter,
and the effective offset clamped to ±200 quarters, and SHALL carry one entry per natural day of the
shown quarter, each with its saved mode, its effective mode derived in core (remote only where a
remote mode is saved, office everywhere else), and whether the day was written. Its counts SHALL
describe the shown quarter by each date against the echoed today: written days up to today by
effective mode, future days with a saved mode as planned remote or office, and future days with no
saved mode as unmarked — each date counted once, however much was written into it ahead of time, so
a past quarter has no planned or unmarked days and a future quarter has no written days. An offset
past the bound SHALL still give the whole clamped quarter. The bridge SHALL own the offset between
snapshots, so changing a day's mode never returns the calendar to today's quarter by accident.

#### Scenario: Echoes today and the shown quarter

- **WHEN** the calendar is asked as of a December `today` with offset 1, and as of a January `today`
  with offset −1
- **THEN** it echoes the asked today and gives the next year's Q1 and the previous year's Q4, one
  entry per natural day from the quarter's first to its last day, leap days included

#### Scenario: Every day carries its saved, effective and written state

- **WHEN** the shown quarter holds a written remote day, a written day with no saved mode, a future
  written-ahead day with no saved mode, and a future day marked office with no blocks
- **THEN** each day's entry carries its saved mode or none, the effective mode derived from it, and
  whether it was written — the future day with no saved mode reading effective office, no saved
  mode, and written

#### Scenario: Counts in the current quarter follow the date

- **WHEN** the current quarter has written days up to today and future days marked remote, marked
  office, written ahead unmarked, and untouched
- **THEN** the counts give the written remote and office up to today, the planned remote and office
  beyond it, and every remaining future day as unmarked, each date once

#### Scenario: Counts in a past quarter have no planned days

- **WHEN** the shown quarter ended before today and has written days and a day carrying a saved mode
  that was never written
- **THEN** the written counts cover its written days by effective mode, and the planned and
  unmarked counts are zero

#### Scenario: Counts in a future quarter have no written days

- **WHEN** the shown quarter starts after today and has a written-ahead day marked remote and a day
  marked office
- **THEN** the written counts are zero, the planned counts cover both marked days, and every other
  day of the quarter is unmarked

#### Scenario: An offset beyond the bound still gives a whole quarter

- **WHEN** the calendar is asked with an offset beyond ±200 quarters
- **THEN** the effective offset is the bound, and the result is the whole quarter that bound names,
  each of its days present, never an empty answer because of the offset

#### Scenario: The calendar offset survives a day-mode change

- **WHEN** the calendar has been shifted one quarter and a day's mode is then changed
- **THEN** the next snapshot's calendar still shows the shifted quarter, with the changed day's
  mode in it, and only an explicit return to today's quarter moves it back

### Requirement: The quarter calendar is planned and toggled from the statistics page

The statistics page SHALL show the calendar quarter the bridge is showing — three months side by side,
wrapping to one per row when they do not fit — headed from the payload echo, never a local count or
clock: the quarter label from the echoed year and quarter, previous and next quarter buttons that ask
the bridge to shift, and a `Current quarter` button only when the echoed offset is not zero. Opening
the page SHALL ask for today's quarter again. Under the header the page SHALL summarize the shown
quarter from the payload's counts alone — written remote and office up to the echoed today, planned
remote and office beyond it, and future unmarked days, each segment only when it counts something.
The months SHALL use a Sun–Sat week header like the date picker, with neighbouring months' days blank
and not clickable. A legend SHALL say the day encoding in words. One click or Space/Enter on a day
SHALL write the contrary of its effective mode to the same saved mode column — explicit office from
an effective remote day, remote from any other — outside app undo and without creating the day's page.
A date up to the echoed today SHALL be the done toggle and a later date the planned toggle, with no
job when the day arrives: the queries reinterpret the same saved mode once its date comes. The toggle
SHALL announce `<date> remote (planned)` or `<date> office` against the echoed today, with
` — will count once the day has notes` when the day has no text blocks. Navigation SHALL be emitted
only once the journal is ready; every surface that opens the page appears only when ready, so no flow
in the app loses a navigation. The calendar SHALL be one Tab station, the `‹`, `›`,
`Current quarter` and `Back` controls staying in visual order. Left and right arrows SHALL move one
day and up and down one week, crossing months and quarters. Home and End SHALL go to the focused
month's first and last day. PageUp and PageDown SHALL move three months keeping the position in the
quarter, clamping the day to the target month's end. Focus SHALL follow the date across snapshots and
quarter changes, never a cell index. Each day cell SHALL be a checkable button whose checked state is
its effective remote mode and whose name carries the long date, the effective mode in words, planned
when past the echoed today, today when it is today, and whether the day was written. A cell SHALL NOT
be a selectable calendar cell: it is a toggle. Its encoding SHALL NOT rest on colour alone: effective
remote is filled and bold, explicit office is bordered, default office is plain, a dot marks a written
day including a written-ahead future day, and a ring marks today.

#### Scenario: Opening shows today's quarter

- **WHEN** the user opens the statistics page from the journal strip
- **THEN** the calendar header shows today's quarter from the payload echo, with no `Current quarter`
  button, and the quarter's three months are shown

#### Scenario: Arrows shift the shown quarter

- **WHEN** the user presses `›` and then `‹`
- **THEN** the header and the months follow the payload echo each time, and the day counts under the
  header are the shown quarter's

#### Scenario: Current quarter returns from a shifted quarter

- **WHEN** the shown offset is not zero and the user presses `Current quarter`
- **THEN** today's quarter is shown again and the button disappears

#### Scenario: Clicking a future day plans it

- **WHEN** the user clicks a future day with no saved mode
- **THEN** remote is written to its saved mode, the cell fills, the note line announces the remote
  planned result with the will-count suffix, the payload's planned remote count grows by one, and no
  day page row is created

#### Scenario: Clicking today changes the done mode

- **WHEN** the user clicks today, already remote
- **THEN** explicit office is written, the note line announces today's office with no planned suffix,
  and clicking again writes remote back

#### Scenario: A planned day counts as done on its date

- **WHEN** a future day is marked remote and that day arrives
- **THEN** before the day arrives the calendar counts it as planned remote, and on its date the same
  saved mode counts as a written remote day, with no job to run

#### Scenario: An unwritten remote day is not in the written counts

- **WHEN** the shown quarter holds a day up to today marked remote that has no text blocks
- **THEN** the written counts exclude it until the day has notes

#### Scenario: The summary reads the payload counts

- **WHEN** the shown quarter's counts have written, planned and unmarked days
- **THEN** the line under the header names each non-empty segment from the counts, and no day of the
  payload is counted in the view

#### Scenario: Cells say their mode without colour alone

- **WHEN** focus lands on a future day with no saved mode and no notes
- **THEN** its accessible name says the long date, office by default, planned and not written, its
  checked state is false, and the legend above the calendar says the encoding in words

#### Scenario: Arrows move one day and one week

- **WHEN** a cell is focused and the user presses Right, Down, Left and Up
- **THEN** focus is on the next day, the day a week later, and back, crossing a month or quarter
  boundary when the move crosses one

#### Scenario: Space and Enter toggle the focused cell

- **WHEN** a cell is focused and the user presses Space, then Enter
- **THEN** the day toggles to the contrary of its effective mode on the first press and back on the
  second, announced as a click announces it

#### Scenario: Home and End go to the month edges

- **WHEN** a cell is focused and the user presses Home, then End
- **THEN** focus is on the first day of the focused month, then on its last day

#### Scenario: PageDown moves three months with the day clamped

- **WHEN** the focused cell is a month's last day and the user presses PageDown
- **THEN** the shown quarter advances by one, focus keeps its position in the quarter, and the day is
  clamped to the target month's end when that month is shorter

#### Scenario: Ctrl+Shift+R toggles the focused calendar cell

- **WHEN** a calendar cell is focused on the statistics page and the user presses `Ctrl+Shift+R`
- **THEN** that day toggles by the same route as a click, with the same announcement

#### Scenario: Navigation waits until ready

- **WHEN** the calendar or the open path would shift or reset the quarter before the journal's first
  snapshot
- **THEN** no navigation is emitted, and no surface that can be reached before ready offers one

### Requirement: The statistics page shows the quarter picture

A non-modal statistics page SHALL open over the column, in Settings style, with the header `Remote work`.
It SHALL show the current quarter's hero — the large fact percentage, the remote and office written counts,
and a bar — then the forecast block, then the quarter calendar, then a quarters table with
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

### Requirement: The keyboard toggles the day in view

`Ctrl+Shift+R` SHALL toggle the day in view between remote and office over its saved mode — a saved
remote becomes no saved mode, and no saved mode or a saved office becomes remote — where the day in view
is the day of the block that holds the caret, the day of the current block row in the journal when no
editor is focused, the open day on a day page, or the focused cell of the quarter calendar on the
statistics page, whose toggle follows the calendar's own rule and announcement. A successful toggle SHALL
announce the result in the note line as `<date> remote` or `<date> office`, with ` (planned)` added when
the date is in the future; marking a day with no text blocks SHALL add ` — will count once the day has
notes`. Where no day is in view (a board, a named page, Settings, the statistics page without a focused
calendar cell, or the search results) it SHALL change no saved mode and SHALL say so in the note line,
without showing the error pane. This does not apply where the embedded board canvas holds keyboard focus
and its web content takes the key, nor while a modal dialog is open: in those cases the documented
board-canvas limitation governs, no mode changes, and the note line need not answer.

#### Scenario: From a block in the journal

- **WHEN** the caret is in a block and the user presses `Ctrl+Shift+R`
- **THEN** that block's day toggles between remote and office

#### Scenario: Turning a remote day off clears it

- **WHEN** a day is remote and the user presses `Ctrl+Shift+R` for it
- **THEN** the day has no saved mode, the note line announces `<date> office`, and its switch is off

#### Scenario: From a day page

- **WHEN** the user presses `Ctrl+Shift+R` while a day page is open
- **THEN** that day toggles between remote and office

#### Scenario: From the journal without an editor

- **WHEN** no editor is focused in the journal, the current block row belongs to a day, and the user
  presses `Ctrl+Shift+R`
- **THEN** that day toggles between remote and office

#### Scenario: Toggle announces the result

- **WHEN** the user toggles a future day to remote from its block
- **THEN** the note line announces `<date> remote (planned)`

#### Scenario: An empty day announces it will count once written

- **WHEN** the user toggles an unwritten future day to remote
- **THEN** the note line announces the remote planned result and that it will count once the day has notes

#### Scenario: Refusal in Settings

- **WHEN** Settings is open and the user presses `Ctrl+Shift+R`
- **THEN** the note line says no journal day is in view, and no day mode changes

#### Scenario: Refusal on the statistics page

- **WHEN** the statistics page is open, no calendar cell is focused, and the user presses `Ctrl+Shift+R`
- **THEN** the note line says no journal day is in view, and no day mode changes

#### Scenario: From a board

- **WHEN** the canvas has focus and the user presses `Ctrl+Shift+R`
- **THEN** no day mode changes

### Requirement: Two day-mode write rules, each deliberate

The journal SHALL have one write rule: the switch, and `Ctrl+Shift+R` where no calendar cell is focused,
write remote or no saved mode. The quarter calendar SHALL keep its own rule: a press on a day, and
`Ctrl+Shift+R` with a calendar cell focused, write the contrary of that day's effective mode, so a remote
day becomes explicitly office. The calendar SHALL be the only route that creates an explicit office day,
including a planned one; the journal SHALL be able to take one away — turning the day on and then off
leaves it office with no saved mode — but SHALL NOT create one. The calendar's legend and its cells'
accessible names SHALL keep speaking of office, and no requirement on this control SHALL be read as
removing them.

#### Scenario: The calendar pins office

- **WHEN** a remote day is pressed in the statistics calendar
- **THEN** that day is explicitly office, its cell is bordered, and the journal's switch for it reads off

#### Scenario: The journal unpins office

- **WHEN** a day is explicitly office and the user turns its journal switch on and then off
- **THEN** the day is office with no saved mode and its calendar cell is plain

#### Scenario: The shortcut keeps the calendar's rule on the calendar

- **WHEN** a calendar cell is focused and the user presses `Ctrl+Shift+R`
- **THEN** the day flips by the calendar's rule, so an office day written there is bordered exactly as a
  press would leave it
