# Proposal

## Why

The journal records what was done but not where it was done. A person who works remotely part of the week
cannot answer "what share of my written days this quarter were remote?" without keeping a separate
spreadsheet. The app already owns every written day and its blocks; the marker belongs here, next to the
notes it describes.

## What Changes

- A journal day can be marked **remote** or not. The flag is keyed by the day's date with a binary value;
  an unmarked written day is not remote, and marking an empty day does not create a page row.
- The journal shows the current calendar quarter's remote share, with **two decimals** (`66.67%`), over the
  days that have at least one block with non-whitespace content.
- Settings lists every quarter that has written days, so past quarters remain visible.
- The flag is set from the day heading in the journal, from the day page header, and with `Ctrl+Shift+R` for
  the day of the focused block.
- The flag travels in the Markdown export as `remote-work:: true` on the journal file and comes back on
  import; an absent property means not remote.
- **BREAKING (schema)**: schema v6 adds the `journal_day` table. An older binary cannot open a v6 database.

## Capabilities

### New Capabilities

- `remote-work`: marking a journal day as remote, the written-day rule, the calendar-quarter percentage
  with two decimals, the journal strip, the Settings history, and the keyboard path.

### Modified Capabilities

- `note-storage`: schema v6 adds a date-keyed `journal_day` table with a binary remote flag and a default of
  not remote.
- `markdown-portability`: journal export writes `remote-work:: true` for a remote day and import reads it
  before the block parser; an absent property imports as not remote.

## Impact

- `lognotes-core`: `JournalDay` and the day `PageView` carry the flag; `Store` gains `remote_on`,
  `set_remote`, and the quarterly count; schema v6 and its migration; export/import parse and render the day
  property.
- `lognotes-qt`: a `set_remote` command and invokable, a journal summary property and history, the day
  heading and page header controls, the journal strip, the Settings section, and the shortcut.
- `lognotes-core/SPEC.md`, `lognotes-qt/SPEC.md`, `architecture.md`, `README.md`, and
  `goal-and-requirements.md` describe the flag and the percentage.
- Tests: migration 5 → 6, the written-day denominator, quarter boundaries, two-decimal formatting, export
  and import round trip, and the live window scenario.
