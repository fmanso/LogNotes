# Design

## Context

Both surfaces render one component, `DayModeControl.qml`: the journal's day heading and the day page's
header, offered by `host.offersDayMode`. QML calls `journal.set_day_mode(date, mode)` with `""`,
`"remote"` or `"office"`; the bridge already maps `""` to no saved mode, so clearing costs no bridge or
core change. `Ctrl+Shift+R` routes through `root.nextDayMode(current)` in `main.qml`. The live test drives
the current pills by object name (`dayModeRemote`, `dayModeOffice`) and asserts their accessible names.
The journal column loads days up to today (`today_chunk`), so a future day is reached only by opening its
date; the statistics calendar keeps its own saved-mode rule.

## Goals / Non-Goals

**Goals:**

- One control, one rule: a day is remote, or it is office by default. A press always flips it; there is
  no no-op.
- Off writes nothing, which is what "office is assumed" means.
- The two surfaces, the keyboard, the spoken result, and the note line tell the same story.

**Non-Goals:**

- Touching core, the schema, the strip, or the calendar's rules.
- Removing the explicit-office state; it still carries planned office days and older data.
- Animation: the app has none, and the flip is one frame.

## Decisions

### Off clears the saved mode

A switch that turns off writes no choice: `set_day_mode(date, "")`, which removes the day's row. The
effective mode stays office, so the fact, the forecast and every count are unchanged. A day that looks
off is then one thing underneath, not two — the asymmetry the pills had (office active with or without a
saved office) disappears. The one state deleted with the pills is the no-op: pressing the control always
flips the day, if it is drawn at all.

### The keyboard toggle follows the switch

`nextDayMode` becomes: `remote` → `""`, anything else → `remote`. Otherwise `Ctrl+Shift+R` on a fresh day
would silently create an explicit office row the switch cannot produce.

### The switch's look is the control's state, in every theme

Designer's description, held to here:

- Caption `Remote`, always that word, never doubling as the state: `theme.scaled(12)`, bold when on;
  `theme.textMuted` off, `theme.text` on hover, focus, or on. Caption and track separated by
  `theme.dvalue(6)`.
- Track `theme.dvalue(34)` × `theme.dvalue(18)`, radius `theme.dvalue(9)`: off, transparent with a
  `theme.dvalue(1)` `theme.border` border; on, filled and bordered `theme.accent`. Thumb
  `theme.dvalue(12)`, inset `theme.dvalue(3)`, travelling `theme.dvalue(16)`: `theme.textFaint` off,
  `theme.page` on — a knockout the accent always contrasts with. (`theme.onMarker` is white in all six
  built-ins and fails against the Dark accent, so it is not used.)
- Focus ring `theme.dvalue(2)` `theme.accent`, offset `theme.dvalue(2)`, radius `theme.dvalue(11)`.
  Hover tints the off track `theme.hover`; the thumb does not move. No motion, ever.
- Fixed geometry: the thumb travels inside the track, so the control's width and height never change with
  state, and the date text never reflows. Hit target is the whole control, height `theme.dvalue(24)`.
- Placement: right edge of the heading row, vertically centred on the date line, `theme.dvalue(8)` clear
  of the date; the track's right edge lines up down the column, not the caption's left. On the day page,
  right-aligned to the page width, no box or rule around it.
- Solid accent, not the calendar's quieter accent tint with a border: a switch's fill is its on state and
  must survive a scan down a column; the calendar is a record and keeps its own encoding.

On and off read without colour: solid track with the thumb at the right and a heavier caption, against an
outlined track with the thumb at the left and a muted caption.

### The control announces itself and its flip

Role `Accessible.Switch` (Qt 6.12.1 has it), `checkable`, `checked` bound to the effective remote mode,
and the accessible name `Remote, <long date>`, plus `, planned` on a future day — the state lives in
`checked`, not in the name. The caption Label is ignored so the control is one node. A flip announces
`<long date> remote` or `<long date> office`, with `, planned` on a future day: the note line is a plain
Label and is never spoken, so without this a keyboard flip is silent to a screen reader.

### Focus survives the write

The column delegate is rebuilt on every write, so the window remembers the date it was focused on and
returns focus to that date's switch, the way it already remembers the calendar's focused date. Without
it the keyboard user lands nowhere and the spoken result has no control under it.

### A future day page says planned

The column ends at today, so a planned day is only ever on its own page. There the header shows the date,
`·` in `theme.textGhost`, `planned` in `theme.textMuted` at `theme.scaled(12)`, only when the day is a
future day and switched on; the word sits after the date, not beside the switch, so it never reads as the
control's caption.

### Two write rules, both deliberate

A day is marked office only where that is a positive statement — the statistics calendar, where a press or
the shortcut with a cell focused records "office" as the contrary of remote, and data saved before this
change. Keeping the calendar's rule is what keeps planned office reachable, which keeps the strip's
`+N office planned` and the forecast's `plannedOffice` honest, and keeps the forecast line's two terms
worth printing. The price is that the journal switch clears and the calendar press pins: two gestures,
each visible in what it leaves behind (a bordered cell, an off switch). Designer's consequence goes in the
spec as a rule: only the calendar creates a pinned office day; the journal can take one away but never
create one. The calendar's legend (`Office (marked)`, `Office (default)`) and its cells' names stay as they
are, and no scenario about the journal's missing Office control is read as removing them.

## Risks

- Days saved as office before this change keep a border in the calendar that the journal can no longer
  produce. Intended: the calendar still produces it, and the data is real.
- The focus-restore requirement touches a delegate that is rebuilt on every write; it needs its own live
  test step, since a passing visual case can still lose the focus.
- `Accessible.announce` is new to this codebase and cannot be asserted by the live test; the change must
  say what was verified by hand.
