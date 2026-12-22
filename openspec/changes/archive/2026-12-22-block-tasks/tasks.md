# Tasks

## 1. Contract (core + bridge + import/export)

- [x] 1.1 `Marker` is `Todo` | `Done`; remove `Marker::next` and the DOING variant; `DOING` read from old
      data or input maps to open. `cycle_marker` goes; `set_marker`, `set_scheduled` keep their rules
      (scheduling a plain block makes it an open task in the same step); `Remove task` clears task state
      and date in one undo step.
- [x] 1.2 Schema v8 migration: `DOING` → `TODO`; `marker IS NULL AND scheduled_date IS NOT NULL` → `TODO`.
      Unit tests for both rows and for an undo after scheduling.
- [x] 1.3 Markdown export writes `TODO`/`DONE` only (never `DOING`); import maps `TODO`/`LATER`/`WAITING`/
      `DOING`/`NOW` → open, `DONE`/`CANCELED`/`CANCELLED` → done, and a `SCHEDULED:` bullet with no marker
      → open task. Round-trip test.
- [x] 1.4 Agent bridge and `lognotes-core/prompts/dump.md`: incoming `DOING` accepted as open; outgoing
      marker JSON and prompt list only `TODO`/`DONE`.
- [x] 1.5 Overdue for open scheduled tasks derived where both surfaces can read it (block rows and agenda
      rows share the rule; done tasks never overdue).

## 2. UI (frontend: true)

- [x] 2.1 `BlockRow.qml`: plain blocks always draw the bullet (hover and editing included) and never a
      box; tasks draw the box instead of the bullet; no `markerBadge`; editor and agenda text start at the
      same x in every state; box target ≥ 24 DIP; hover tint on task boxes only.
- [x] 2.2 Task box is a CheckBox named `Task: <block text>`, checked = done, on block rows and agenda rows;
      clicking toggles done; plain blocks expose no control.
- [x] 2.3 `Ctrl+Enter` makes/toggles/reopens (never removes); slash commands `Task`, `Done`, `Remove task`
      replace the marker cycle; remove DOING from the menu; update the shortcuts help entry; Settings
      theme preview draws open and done boxes.
- [x] 2.4 Overdue chip reads `Overdue · <date>` on block rows as well as agenda rows; done tasks neutral.
- [x] 2.5 Live test: plain block bullet on hover/editing; task box appears only on tasks; scheduling makes
      a task; clearing date keeps it; `Remove task` clears both; `Ctrl+Enter` rules; box toggle; overdue
      text; agenda open-only; existing DOING row reads open; export/import round trip. Update screenshots.

## 3. Specs and docs

- [x] 3.1 Land the change under `openspec/changes/<name>/`; apply the deltas to `block-tasks` (new),
      `accessibility`, `keyboard-shortcuts`, `markdown-portability` on archive.
- [x] 3.2 Update `lognotes-qt/SPEC.md` (marker box, agenda checkbox, slash commands, help table),
      `lognotes-core/SPEC.md` (marker cycle table, `cycle_marker`, export/import mapping), `dump.md`.
- [x] 3.3 Gates: `make lint`, `make test`, `make qml-diagnostics`, `make livetest` (Wayland xcb path),
      `make spec-coverage`, `openspec validate --all`.

## Size and labels

- Size: **M** (two dependent tickets: contract blocks UI).
- `frontend: true` for ticket 2; `frontend: false` for ticket 1.
