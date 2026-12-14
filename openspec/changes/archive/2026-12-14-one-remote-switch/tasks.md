# Tasks

## 1. The switch

- [x] 1.1 Turn `DayModeControl` into the single Remote switch for both surfaces, to the design above:
      caption `Remote`, track and thumb geometry in `theme.dvalue`, type in `theme.scaled`, solid accent
      when on, outlined when off, no motion, fixed size, right-aligned in the heading row and on the day
      page header, `host.rebuilding = true` before the write, off writes `""`, on writes `"remote"`.
- [x] 1.2 Object name `dayModeSwitch` on both surfaces; a switch role where the Qt build has the enum and
      the closest checkable role where it does not, with the checked state and the announcement carrying
      the meaning; checkable, checked bound to the effective remote mode, name `Remote, <long date>` with
      `, planned` on a future day; caption ignored; announce the flip with `Accessible.announce`, and say
      in the change what was verified by hand.
- [x] 1.3 Return focus to that date's switch after the rebuild, the way the calendar remembers its
      focused date.

## 2. The keyboard rule and the planned word

- [x] 2.1 `root.nextDayMode` in `main.qml`: `remote` → `""`, anything else → `remote`; announcements
      unchanged, including `(planned)` and the will-count suffix.
- [x] 2.2 The day page header adds `· planned` for a future day whose switch is on, from the date against
      today, in theme tokens.
- [x] 2.3 Confirm the calendar's focused-cell toggle keeps its own rule and announcement.

## 3. Live test

- [x] 3.1 Replace the `dayModeOffice` / `dayModeRemote` steps: a fresh day is off; the switch stores
      remote; turning it off clears the row; both surfaces show the same state; the accessible name of
      each state; one press flips; `Ctrl+Shift+R` clears a remote day; a day saved as office reads off
      and turning it on writes remote; focus is back on the same date's switch after the flip.
- [x] 3.2 Keep coverage that a cleared day is not planned office and that the statistics calendar still
      writes explicit office; drop the office no-op case, which no longer exists. Add the two cross-surface
      steps: a calendar press on a remote day leaves an explicit office day with the journal switch off,
      and switching that day on and off in the journal leaves it plain in the calendar.
- [x] 3.3 Screenshots of on and off in light and dark, and one future day page showing `· planned`.

## 4. Specs and docs

- [x] 4.1 Apply this delta to `openspec/specs/remote-work/spec.md` on archive.
- [x] 4.2 Update `lognotes-qt/SPEC.md`'s Remote work section: one switch, off clears, the calendar is the
      only place that writes office, the flip is announced.
- [x] 4.3 `make lint`, `make test`, `make livetest` (offscreen, isolated `TMPDIR`), `make spec-coverage`.

## 5. Size and labels

- Size: **S** (one ticket, a few dependent files, no core or bridge change).
- `frontend: true`.
