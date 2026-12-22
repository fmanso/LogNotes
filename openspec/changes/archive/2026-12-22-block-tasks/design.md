# Design

## Context

`BlockRow.qml` draws a 5 DIP dot only when the block has no marker and is not hovered and the editor is not
focused; the 14×14 `blockCheck` box appears when the block has a marker, is hovered, or is edited. A badge
shows TODO / DOING / DONE. `cycle_marker` walks none → TODO → DOING → DONE and is called by the box and by
`Ctrl+Enter`. `set_scheduled` sets the date and marks a plain block TODO in the same step. The agenda lists
open tasks by date and its rows check done with `set_marker(DONE)`. `Row.overdue` exists only on agenda
rows. Markdown export/import carry `TODO` / `DOING` / `DONE` and `SCHEDULED:`; import maps LATER, WAITING,
NOW etc. onto those three. `agent-tasks` creates `TODO` children and closes them `DONE`. Schema is v7.

## Decisions

### A task is a task state; a date is a property of it

Three states: plain, open task (TODO), done task (DONE). A task may carry a scheduled date or not.

- A plain block with a date is not a reachable state: the UI never writes it, import turns `SCHEDULED:` on a
  marker-less bullet into an open task, and a migration turns any existing such row into an open task.
- Scheduling (`Ctrl+Shift+S`, `/Scheduled`) on a plain block makes it an open task with that date in one
  undo step. Clearing the date (`Clear date` or the picker's clear) keeps the task and its done state; the
  block simply leaves the agenda.
- A task with no date exists: `Ctrl+Enter` or `/Task` creates one, and agents create them. It has a
  checkbox, is not in the agenda, and the agent can still mark it done.
- Why not "a task is a block with a date" (rejected): agent tasks are created unscheduled and must be
  tasks; an undated "call the plumber" must stay open; a done task whose date is cleared must not stop
  being a task. Scheduling remains the main human route, so picking a date still turns a bullet into a
  task.

### The look, in the same 14-DIP gutter slot

The text starts at the same x in every state, so nothing reflows when a block becomes a task or is ticked.

| State | Gutter | Text | Trailing chip |
| --- | --- | --- | --- |
| Plain | 5 DIP dot, `theme.textGhost`, accent when folded; always, hover and editing included | `theme.text` | none |
| Open task, no date | empty 14 DIP square, 1 DIP `theme.warning` border | `theme.text` | none |
| Open task, scheduled | same empty square | `theme.text` | date chip `theme.chipBg` / `theme.textFaint`, `theme.scaled(11)` |
| Open task, overdue | same empty square | `theme.text` | chip `theme.dangerBg` / `theme.danger`, text `Overdue · <date>` |
| Done task | filled `theme.success` square, 1 DIP border, `theme.page` tick, `theme.scaled(10)`, bold | `theme.textFaint`, strike-through | its date if it had one, neutral chip, never `Overdue` |

- The task box replaces the bullet — no dot beside a task. No badge, ever. Hovering a task box tints it
  `theme.hover` with a pointer cursor; hovering or editing a plain block changes nothing.
- Overdue applies to open scheduled tasks only, with the same rule on block rows and agenda rows: a date
  before today reads `Overdue · <date>`, so it survives greyscale and is spoken, because the chip's
  accessible name is its text.
- Done reads by three cues at once: tick, strike-through and dimmed text. Clicking a done task's box
  reopens it.

### The routes to make, close and remove a task

| Route | Plain block | Open task | Done task |
| --- | --- | --- | --- |
| `Ctrl+Shift+S` → pick a date | open task with that date (one undo step) | date set | date set, stays done |
| `Ctrl+Enter` | open task, no date | done | open |
| Slash `Task` / `Done` / `Remove task` | `Task`: open task; `Done`: done task | `Done`: done; `Remove task`: plain | `Remove task`: plain |
| Click the box (tasks only) | not offered | done | open |

- `Ctrl+Enter` never returns a task to plain: an accidental double press must not silently delete the task.
- `Remove task` is the one way back to plain; on a scheduled task it clears task state and date in one undo
  step (a date without a task is the state we are not keeping). On an unscheduled task it just makes the
  block plain.
- Each route is one undo step.
- Trade-off accepted: there is no one-click way to turn a plain block into a task from the gutter, because
  nothing is drawn there until it is a task. A pointer user types `/` in the block (the block must be
  clicked to type anyway) or uses `/Scheduled`; the keyboard keeps `Ctrl+Enter` and `Ctrl+Shift+S`.

### Accessibility

The box on a block row and on an agenda row is the same control: role `Accessible.CheckBox`, `checkable`,
`checked` = done, name `Task: <block text>` (the row's text, not markdown). Plain blocks have no control in
the gutter. The 24×24 hit target stays for task boxes only, and a press on the text still edits. Today's
names (`Set block marker`, `Block marker: TODO`, `Mark done`, `Done`) are replaced by that one rule.

### Removing DOING, everywhere

- Model: `Marker` has `Todo` and `Done`; `Marker::next` and the cycle go; `DOING` read from old data or input
  maps to open.
- Slash menu: drop DOING; the status commands are `Task` ("todo task"), `Done` ("done complete"),
  `Remove task` ("remove status clear marker remove task"), plus `Scheduled` and `Clear date` unchanged.
- Shortcuts help: `Ctrl+Enter` reads "Make the block a task, or mark it done"; `Ctrl+Shift+S` unchanged.
- Import: `TODO`, `LATER`, `WAITING`, `DOING`, `NOW` → open; `DONE`, `CANCELED`, `CANCELLED` → done; a
  bullet with `SCHEDULED:` and no marker → open task.
- Export: `TODO` for open, `DONE` for done, `SCHEDULED: <date>` as today; never `DOING`.
- Agent bridge and dump prompt: incoming `DOING` accepted as open; outgoing marker JSON and the dump prompt
  list only `TODO` / `DONE`.
- Schema v8 migration: `marker = 'TODO'` where `marker = 'DOING'`; `marker = 'TODO'` where
  `marker IS NULL AND scheduled_date IS NOT NULL`.
- Settings theme preview: the three marker chips become an open box and a done box.

## Risks

- Existing blocks marked TODO now show a checkbox where before the box was hover-only — intended, they are
  tasks.
- Removing the badge changes the text column start for marked blocks; the livetest layout steps and
  screenshots are the check.
- Specs and docs that still describe the cycle, the marker box on hover, DOING in the menu and the help table
  must move in the same PR: `accessibility`, `keyboard-shortcuts`, `markdown-portability`,
  `lognotes-qt/SPEC.md`, `lognotes-core/SPEC.md`, `lognotes-core/prompts/dump.md`.
