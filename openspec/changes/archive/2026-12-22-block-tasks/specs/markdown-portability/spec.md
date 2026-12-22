# Spec Delta

## MODIFIED Requirements

### Requirement: Export writes the whole graph in Logseq's shape

The app SHALL write every page and every written journal day under `pages/` and `journals/`, one bullet per
block, with the nesting, task markers, and `SCHEDULED` dates Logseq 0.x reads. An open task SHALL be
written as `TODO` and a done task as `DONE`; `DOING` SHALL NOT be written. A board page SHALL also write its
canvas as `boards/<name>.excalidraw`, which Logseq ignores.

#### Scenario: Export a graph

- **WHEN** the user exports to a folder
- **THEN** each page is `pages/<name>.md`, each day is `journals/YYYY_MM_DD.md`, and every block, marker,
  schedule, and nesting level is present

#### Scenario: Task markers export as TODO and DONE

- **WHEN** a graph with an open task, a scheduled task and a done task is exported
- **THEN** the files carry `TODO` or `DONE` and `SCHEDULED: <date>`, never `DOING`, and importing them
  again restores the same states

#### Scenario: Names that are paths

- **WHEN** a page name contains `/`, `:`, or `\`
- **THEN** the file name escapes those characters and the page name survives a round trip

#### Scenario: Board document

- **WHEN** a page is a board
- **THEN** its document is written under `boards/` and the `pages/` and `journals/` folders stay the shape
  Logseq reads

### Requirement: Import reads a Logseq 0.x folder tolerantly

The app SHALL read `pages/` and `journals/`, accepting tabs or spaces at any indent step, unknown
`property::` lines, single-colon deadline lines, multi-line blocks, and Logseq's extra task markers mapped
onto two task states: `TODO`, `LATER`, `WAITING`, `DOING` and `NOW` are an open task, and `DONE`,
`CANCELED` and `CANCELLED` are a done task; a bullet with `SCHEDULED:` and no marker is an open task. It
SHALL also read `boards/` documents when a page carries the board marker. A marked file that carries bullets
SHALL refuse the whole folder and change nothing; an unmarked page with bullets SHALL still import as an
ordinary page.

#### Scenario: A real Logseq page

- **WHEN** a page file uses tabs, an `id::` property, and a `LATER` marker
- **THEN** the blocks import with their nesting, the property is ignored, and the marker is `TODO`

#### Scenario: Every Logseq marker maps to open or done

- **WHEN** a folder contains `TODO`, `LATER`, `WAITING`, `DOING`, `NOW`, `DONE`, `CANCELED` or `CANCELLED`
- **THEN** the first five import as open tasks and the last three as done tasks

#### Scenario: A dated unmarked bullet imports as a task

- **WHEN** a page file has `SCHEDULED:` on a bullet with no marker
- **THEN** the block imports as an open task with that date

#### Scenario: A date file name

- **WHEN** a journal file is named `2026_11_02.md` or `2026-11-02.md`
- **THEN** its blocks import into the journal day `2026-11-02`

#### Scenario: Board document

- **WHEN** `pages/Auth flow.md` carries the board marker and `boards/Auth flow.excalidraw` exists
- **THEN** the page imports as a board with its document

#### Scenario: Plain page with bullets

- **WHEN** a page file has no board marker and contains bullets
- **THEN** it imports as an ordinary page with its blocks
