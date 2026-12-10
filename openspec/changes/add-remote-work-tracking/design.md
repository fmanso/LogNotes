# Design

## Context

A journal day is a `page` row with `kind = 'journal'`; its blocks hang off it. An unwritten day has no page row
and no block, and the journal column still shows a heading for it. A page row can exist with zero blocks after
every block is deleted.

The journal column is a `ListView` of rows: a `heading` per day, then its blocks. The day page has a
`page-header` row with the star and the page menu. Schema v5 is current; the board work already proved the
migration pattern and the test fixtures.

See `proposal.md` for motivation and `specs/remote-work/spec.md` for the behavior.

## Goals / Non-Goals

**Goals:**

- One binary flag per journal date, readable and writable without creating a page row.
- A written-day boundary that matches what a person means by "a day I wrote something".
- Calendar-quarter counts and a two-decimal percentage, computed in one place.
- The flag set from the journal heading, the day page header, and the keyboard.

**Non-Goals:**

- Weekends, holidays, part-time schedules, or a "non-work day" state.
- Per-project or per-block remote tracking.
- A chart or trend line beyond the quarter list.
- Changing the star, visit order, or any existing undo behavior.

## Decisions

### The flag lives in a date-keyed table, not on `page`

```sql
CREATE TABLE journal_day (
  date   TEXT PRIMARY KEY,
  remote INTEGER NOT NULL DEFAULT 0 CHECK (remote IN (0,1))
);
```

A page row is created only when a block is written. Marking a day must not break that promise, and a day can
be marked before it has notes. A `page.remote_work` column would force one of two bad choices: create a page
row on mark, or offer the flag only after the first block. The table keys on the date instead, so the flag
exists independently and joins to a page only when one exists.

Alternatives considered: a `page` column (rejected for the page-row invariant); a `setting` entry per date
(rejected because it is not a schema-level value and cannot be queried by range); a block property (rejected
because a day is not a block).

### A written day has a non-whitespace block

The denominator is a journal page with at least one block whose `trim(content, ' ' || char(9) || char(10) ||
char(13))` is not empty. A page with only an empty block after a deletion is not a written day. A marked day
with no blocks is stored but does not count.

### Quarters are calendar quarters, computed from local today

`Q1` is January–March, `Q2` April–June, `Q3` July–September, `Q4` October–December. The current quarter comes
from the local date, not from the newest day loaded in the column: scrolling to an old month must not change
the summary. The quarter key is `(year, quarter)`.

### The percentage is formatted once, with two decimals

`remote / written * 100`, formatted as `{:.2}`. The backend sends `percent` as a string (or no value) so the
journal strip, the Settings list, and the tests all read the same representation. A quarter with no written
days has no percentage.

### `set_remote` is metadata, outside app undo

A direct `Store::set_remote(date, remote)` upserts `journal_day`, outside the `Action` history, like the star
and the visit counter. The command produces a fresh snapshot so the heading and the summary update. The
import is the exception: it writes the flags through `Action::SetRemote` so one import undo restores the
previous flags with the previous blocks.

### The journal carries the summary and the history

`Snapshot` gains the current `RemoteQuarter` and the list of quarters with data. `Journal` exposes two JSON
properties:

```json
{"label":"Q4 2026","remote":3,"written":5,"percent":"60.00"}
[{"label":"Q4 2026","remote":3,"written":5,"percent":"60.00"}, …]
```

The current quarter is always present, with zero counts when it has no written days. The history lists only
quarters with written days, newest first.

### One row role makes both controls local

`Row` gains `remote: bool`. The day heading sets it from `journal_day`; the day `page-header` sets it from
`PageView`. The heading delegate and the page header delegate draw the same compact checkable control and call
`journal.set_remote(model.date, !model.remote)`.

The shortcut needs the date without a delegate click. In the journal, the delegate exposes `rowDate` and
`rowRemote` from its model, and the shortcut reads the row at `focusRow`. On a day page, the `Journal` exposes
`page_remote`, set by the snapshot, and the shortcut uses `root.activePage` when it matches a date.

### The journal strip and Settings share the JSON

A slim strip above the journal list shows the current quarter. It is visible only when `journal.view ===
"journal"`, and the list's top moves below it. Settings gets a `REMOTE WORK` section with one row per history
entry. Both read the same properties, so a mark cannot update one and leave the other stale.

## Risks / Trade-offs

- **Marking an empty day has no visible percentage effect** -> the checkbox shows the stored state; the strip
  says "no written days" only for the quarter, and the day starts counting on its first block.
- **An empty marked day cannot be exported** because the exporter writes only journal pages; the flag is
  local until the day is written. Accepted: an empty day is not part of the percentage either.
- **The import file wins** -> a journal file without `remote-work` clears a previously remote day in Merge
  mode. This matches the block replace rule; documented in the spec.
- **A history query on every snapshot** -> at personal scale it is a grouped scan over journal pages; the
  worker runs it off the GUI thread.
- **The heading control crowds the date** -> keep it compact and right-aligned; the day label keeps the
  remaining width.
- **The two-decimal dot is not locale-aware** -> the spec fixes the form; a locale-aware format can be a later
  change.
- **v6 is one-way** -> a v5 binary refuses a v6 file; the pre-migration copy is the rollback.

## Migration Plan

1. Schema v6: create `journal_day`, bump the version, add a v5 fixture and migration tests.
2. Core: `remote_on`, `set_remote`, `remote_quarters`, `JournalDay.remote`, `PageView.remote`, quarter math.
3. Export/import: write and read `remote-work:: true`, with an undoable `Action::SetRemote` on import.
4. Journal: the command, the `remote` role, the current/history properties, `page_remote`.
5. QML: heading and page-header controls, the journal strip, the Settings section, `Ctrl+Shift+R`.
6. Docs and the live test.

Rollback: restore the pre-migration copy and the previous binary.

## Open Questions

None that change the spec or the task breakdown.
