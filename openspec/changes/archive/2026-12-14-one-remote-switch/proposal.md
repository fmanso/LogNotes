# Proposal

## Why

A journal day's heading and a day page's header each carry a `Remote | Office` pair of pills. Office is
what a day already is unless it is remote, so the Office pill asks a question with a known answer, costs a
click to leave a state the day never entered, and makes the pair look like a choice of two equal options
when only one of them is a decision. The pair also takes 194 DIP of the heading, which the date needs.

## What Changes

- The two pills become **one Remote switch** for the day, on both surfaces: caption `Remote`, a track, and
  a thumb. Office is assumed and has no control.
- Turning the switch off **clears** the day's saved mode instead of writing Office. A day that is not
  remote stores nothing.
- `Ctrl+Shift+R` follows the same rule, so the keyboard and the switch cannot disagree: remote becomes no
  saved mode, anything else becomes remote.
- The flip is **spoken**: turning a day remote or office announces the result to assistive technology,
  which the note line does not do today.
- A day page for a future day adds `· planned` after its date when the day is switched on, since the
  journal column ends at today and the switch alone cannot say that the mark is a plan.
- Focus stays on that day's switch after the write rebuilds the column, so a keyboard user is not dropped.
- Explicit office stays reachable where it still means something: the statistics calendar writes the
  contrary of a day's effective mode, so a remote day clicked there becomes explicitly office. Planned
  office days and the journal strip's `+N office planned` keep their source, and days saved as office
  before this change keep their meaning and their border.
- What does not change: the core model (`remote`, `office`, or none), the schema, the statistics, the
  calendar's cells and encoding, the strip, imports and exports.

## Out of scope

- Redesigning the statistics page or its calendar.
- Dropping the explicit-office state from the model or migrating the data already saved.
- A new planned/done field: the date still interprets the saved mode.
- Writing Office from anywhere in the journal.
