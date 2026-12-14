# Remote Work Specification — Delta

## MODIFIED Requirements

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
mode rather than write office. Turning it on SHALL save remote. A press SHALL always flip the day: there SHALL be no state in
which the switch is drawn and does nothing.

The switch SHALL be one checkable control whose checked state is the effective remote mode, captioned
`Remote` in every state, with a track and a thumb whose on and off positions differ without relying on
colour: the on track is filled with the accent and its thumb sits at the right end with a bold caption,
the off track is outlined and its thumb sits at the left end with a muted caption. Its geometry SHALL NOT
change with its state, so the date text never reflows. It SHALL keep the focus ring, Tab focus, and
Space/Enter activation every other custom control has, and SHALL carry the accessible role of a switch
with the name `Remote, <long date>` and `, planned` on a future day; the state SHALL be reported through
its checked state, not its name. A flip SHALL be announced to assistive technology as `<long date>
remote` or `<long date> office`, with `, planned` on a future day. After a flip the keyboard focus SHALL
remain on that date's switch.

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
  page header and the calendar cell for that day all show the same day

#### Scenario: A flip is spoken and focus stays

- **WHEN** the switch is flipped by keyboard or pointer
- **THEN** the result is announced once to assistive technology, and focus is still on that date's
  switch afterwards

#### Scenario: A future day page says planned

- **WHEN** a future day's switch is on and its page is open
- **THEN** the header shows `· planned` after the date, the announcement includes planned, and the day is
  not yet in the fact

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

#### Scenario: Toggle announces the result

- **WHEN** the user toggles a future day to remote from its block
- **THEN** the note line announces `<date> remote (planned)`

#### Scenario: Refusal in Settings

- **WHEN** Settings is open and the user presses `Ctrl+Shift+R`
- **THEN** the note line says no journal day is in view, and no day mode changes

## ADDED Requirements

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

## Not modified, deliberately

- **The quarter calendar is planned and toggled from the statistics page** — its rule (the contrary of
  the effective mode, so explicit office from a remote day) is what keeps a planned office day reachable,
  and the added requirement above names it as deliberate. Its legend and cell names are unchanged.
- **The journal shows the current quarter** — `+N office planned` still reports saved office days.
- **The current quarter has a forecast** — `plannedOffice` still counts explicitly saved office days, so
  the forecast line's `%1 remote planned · %2 office planned` wording is unchanged.
- **The remote share is per calendar quarter** and **Only written days count** — clearing a mode does not
  touch a count, because the effective mode is office either way.
- `accessibility` and `keyboard-shortcuts`: the existing name, role, focus-ring, Tab and Enter/Space
  requirements cover the switch; the shortcuts help line stays accurate.
