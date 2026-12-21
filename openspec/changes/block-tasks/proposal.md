# Proposal

## Why

Every block in LogNotes shows a checkbox instead of a bullet: the 14×14 marker box replaces the bullet as
soon as a block is hovered or edited, and stays once the block carries a marker. Marking is a four-state
cycle — none → TODO → DOING → DONE — and the DOING state is not wanted. A checkbox should mean "this is a
task", and nothing else should look like one.

## What Changes

- A block is **plain**, an **open task** (TODO) or a **done task** (DONE). **DOING is deleted** from the
  model, the cycle, the badge, the menu, import and export.
- A task may carry an optional **scheduled date**; a plain block keeps its bullet always, hover and editing
  included. The TODO / DOING / DONE badge is removed: the box, the tick and the strike-through say the
  state.
- **Scheduling a plain block makes it an open task** in the same undo step (already the core rule);
  clearing the date leaves the task. Removing a task is `/Remove task`, which also clears its date.
- `Ctrl+Enter` makes a plain block a task, marks an open task done, reopens a done task — it never returns a
  task to plain. The box is drawn only on tasks and toggles done.
- An overdue open task says **`Overdue · <date>`** in its chip on block rows as well as in the agenda; a
  done task never reads overdue.
- Existing data migrates on open: `DOING` becomes open, and a dated row with no marker becomes an open
  task. Import maps Logseq's markers onto open/done; export writes only `TODO` and `DONE`.
- The task box is one accessible control: role CheckBox, checked meaning done, named `Task: <block text>`,
  on block rows and agenda rows alike. Plain blocks have no gutter control.
- Settings' theme preview draws an open box and a done box instead of the TODO / DOING / DONE chips.

## Out of scope

- Changing what the agenda lists or its date horizon.
- New shortcuts, a context menu, or scheduling from the date picker's other entries.
- Agent task creation: agents still create unscheduled TODO children and close them to DONE.
- Reading more Logseq properties on import.
