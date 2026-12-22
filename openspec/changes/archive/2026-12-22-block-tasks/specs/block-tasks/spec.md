# Block Tasks Specification

## Purpose
A block is a task only when it carries a task state, so a checkbox means "task" and nothing else: plain
blocks keep their bullet, tasks can be open or done with an optional scheduled date, and the in-between
DOING state does not exist.

## ADDED Requirements

### Requirement: A block is a task by its task state

A block SHALL have one of three task states: plain, open task (saved marker `TODO`), or done task (saved
marker `DONE`). A task MAY carry a scheduled date or no date. There SHALL be no DOING state, no in-between
state and no separate task flag. Scheduling a plain block SHALL make it an open task with that date in the
same undo step. Clearing the date of a task SHALL leave its task state unchanged. The UI SHALL never write
a block that has a scheduled date and no task state.

#### Scenario: Plain, open and done

- **WHEN** a block has no marker, is marked `TODO`, or is marked `DONE`
- **THEN** it is a plain block, an open task, or a done task respectively

#### Scenario: A task keeps its state without a date

- **WHEN** the user creates a task and never schedules it, or clears a task's scheduled date
- **THEN** the block is still a task with the same done state and its checkbox stays

#### Scenario: Scheduling makes a task

- **WHEN** the user schedules a plain block for a date
- **THEN** it is an open task with that date after one undo step, and one undo makes it plain again

#### Scenario: Clearing a date leaves the task

- **WHEN** the user clears the scheduled date of an open or done task
- **THEN** the task state and done state are unchanged, the block leaves the agenda, and the checkbox stays

#### Scenario: A dated unmarked block becomes an open task

- **WHEN** import reads `SCHEDULED:` on a bullet with no marker, or the v8 migration finds such a row
- **THEN** the block is an open task with that date

### Requirement: Only a task draws a checkbox

The gutter of a plain block SHALL show its bullet in every state, hover and editing included, and SHALL
offer no control there. A task SHALL show a checkbox box instead of the bullet, and no bullet beside it.
The task box SHALL be the same size and in the same gutter slot as the bullet, so the text starts at the
same place in every state. No TODO, DOING or DONE badge SHALL be drawn beside the box. The task box SHALL
have a hit target of at least 24 DIP in both directions, and a press on the block's text SHALL still start
editing.

#### Scenario: A plain block has no checkbox

- **WHEN** a plain block is shown, hovered, or being edited
- **THEN** its gutter shows the bullet and no checkbox, and the block offers no task control to the pointer
  or to assistive technology

#### Scenario: Only a task draws a checkbox

- **WHEN** a block carries a task state, open or done
- **THEN** the gutter shows the box instead of the bullet, and no badge is drawn beside it

#### Scenario: The box target

- **WHEN** a task's box is on screen near the start of its text
- **THEN** its target is at least 24 DIP in both directions, and a press on the text still starts editing

### Requirement: Done and overdue read without colour

A done task SHALL read as done by a ticked filled box, a strike-through and dimmed text, together. An open
scheduled task whose date is before today SHALL show `Overdue · <date>` in its date chip on a block row and
on an agenda row alike. A done task SHALL NOT read as overdue, and an open scheduled task whose date is
today or later SHALL show its date without the word.

#### Scenario: Done reads in greyscale

- **WHEN** a done task is shown
- **THEN** it shows a ticked box, strike-through text and dimmed text, and its date chip (if any) is neutral

#### Scenario: Overdue says so

- **WHEN** an open task's scheduled date is before today, on its block row or in the agenda
- **THEN** its chip reads `Overdue · <date>`

#### Scenario: A done task is never overdue

- **WHEN** a done task's scheduled date is before today
- **THEN** its chip shows the date without the word Overdue

### Requirement: The routes that make, close and remove a task

`Ctrl+Enter` SHALL make a plain block an open task with no date, mark an open task done, and reopen a done
task to open — it SHALL never return a task to plain. The slash commands `Task`, `Done` and `Remove task`
SHALL set the open, done and plain states respectively. `Remove task` on a scheduled task SHALL also clear
its scheduled date. Clicking the task box SHALL mark an open task done and reopen a done task; a plain
block has no box. Each of these SHALL be one undo step.

#### Scenario: Ctrl+Enter creates and toggles, never deletes

- **WHEN** `Ctrl+Enter` is pressed on a plain block, on an open task, or on a done task
- **THEN** it becomes an open task, becomes done, or reopens, respectively

#### Scenario: The box toggles done

- **WHEN** the box of an open task is clicked, and then clicked again
- **THEN** the task becomes done, then open again

#### Scenario: Remove task returns the block to plain

- **WHEN** the user runs `Remove task` on an open or done task
- **THEN** the block is plain, and if it had a scheduled date the date is cleared in the same undo step

#### Scenario: Slash commands set each state

- **WHEN** the user runs `Task`, `Done`, or `Remove task` on a block
- **THEN** the block is an open task, a done task, or a plain block respectively

### Requirement: The task box is one accessible control

A task's box SHALL be a checkable control with role CheckBox, whose checked state is done, named
`Task: <block text>` (the block's text, not markdown), on a block row and on an agenda row alike. A plain
block SHALL offer no such control.

#### Scenario: A task box announces itself

- **WHEN** a task's box is on screen
- **THEN** assistive technology reports a CheckBox named `Task: <block text>`, unchecked while open and
  checked while done

#### Scenario: An agenda row is the same control

- **WHEN** an open task is listed in the agenda
- **THEN** its checkbox is the same control, named `Task: <block text>`, unchecked

### Requirement: DOING is gone from every surface

No surface SHALL offer, display or write `DOING`: the slash menu, the shortcuts help, the task box and its
badge, the theme preview and Markdown export. A block stored as `DOING` before this change SHALL read,
count and export as an open task. The shortcuts help SHALL describe `Ctrl+Enter` as making the block a task
or marking it done.

#### Scenario: No surface offers DOING

- **WHEN** the user opens the slash menu, the shortcuts help, the theme preview or exports a graph
- **THEN** no surface offers, displays or writes `DOING`

#### Scenario: Existing DOING rows open

- **WHEN** a block stored as `DOING` is shown, listed in the agenda or exported
- **THEN** it reads as an open task and exports as `TODO`

#### Scenario: Help wording

- **WHEN** the shortcuts help opens
- **THEN** the `Ctrl+Enter` entry says it makes the block a task or marks it done

### Requirement: Import and export speak two task states

Import SHALL map `TODO`, `LATER`, `WAITING`, `DOING` and `NOW` to an open task, and `DONE`, `CANCELED` and
`CANCELLED` to a done task; a bullet carrying `SCHEDULED:` with no marker SHALL import as an open task.
Export SHALL write `TODO` for an open task and `DONE` for a done task, with `SCHEDULED: <date>` when a date
is set, and SHALL never write `DOING`.

#### Scenario: Import maps every Logseq marker

- **WHEN** a folder contains `TODO`, `LATER`, `WAITING`, `DOING`, `NOW`, `DONE`, `CANCELED` or `CANCELLED`
- **THEN** the first five import as open tasks and the last three as done tasks

#### Scenario: A dated unmarked bullet imports as a task

- **WHEN** a page file has `- SCHEDULED: <2026-12-18> text` with no marker
- **THEN** the block imports as an open task with that date

#### Scenario: Export keeps working with Logseq

- **WHEN** a graph with an open task, a scheduled task and a done task is exported
- **THEN** the files carry `TODO` or `DONE` and `SCHEDULED: <date>`, never `DOING`, and importing them
  again restores the same states

### Requirement: The agenda lists open scheduled tasks only

An open task with a scheduled date within the agenda's horizon SHALL be listed in the agenda; a done task
and a task with no date SHALL NOT. Checking an agenda row SHALL mark the task done and the row SHALL leave
the agenda; reopening the task on its block SHALL put it back in the agenda when its date is still due.

#### Scenario: The agenda lists open scheduled tasks only

- **WHEN** a task is due, done, or has no date
- **THEN** only the open due task is in the agenda; checking it there marks it done and the row leaves

#### Scenario: Reopening a task brings it back

- **WHEN** a done scheduled task is reopened on its block and its date is still due
- **THEN** it is listed in the agenda again

### Requirement: An agent task is an undated task

A task created by an agent SHALL be an open task with no scheduled date, shown with its checkbox and no
date chip, in no agenda until scheduled, and the agent SHALL still be able to mark it done.

#### Scenario: An agent task is an undated task

- **WHEN** an agent creates a task
- **THEN** it is an open task with a checkbox and no date chip, appears in no agenda, and the agent can mark
  it done

### Requirement: The theme preview draws the task boxes

The Settings theme preview SHALL draw an open task box and a done task box instead of the TODO, DOING and
DONE chips.

#### Scenario: The preview shows both task boxes

- **WHEN** Settings shows the theme preview
- **THEN** an open box with the warning border and a done box with the success fill are drawn, and no
  marker chip is drawn
