# Spec Delta

## MODIFIED Requirements

### Requirement: Export writes the whole graph in Logseq's shape

The app SHALL write every page and every written journal day under `pages/` and `journals/`, one bullet per
block, with the nesting, task markers, and `SCHEDULED` dates Logseq 0.x reads. A board page SHALL also write
its canvas as `boards/<name>.excalidraw`, which Logseq ignores.

#### Scenario: Export a graph

- **WHEN** the user exports to a folder
- **THEN** each page is `pages/<name>.md`, each day is `journals/YYYY_MM_DD.md`, and every block, marker,
  schedule, and nesting level is present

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
onto TODO, DOING, or DONE. It SHALL also read `boards/` documents when a page carries the board marker.

#### Scenario: A real Logseq page

- **WHEN** a page file uses tabs, an `id::` property, and a `LATER` marker
- **THEN** the blocks import with their nesting, the property is ignored, and the marker is TODO

#### Scenario: A date file name

- **WHEN** a journal file is named `2026_11_02.md` or `2026-11-02.md`
- **THEN** its blocks import into the journal day `2026-11-02`

#### Scenario: Board document

- **WHEN** `pages/Auth flow.md` carries the board marker and `boards/Auth flow.excalidraw` exists
- **THEN** the page imports as a board with its document

### Requirement: Import is one atomic action

Import SHALL read every file before writing, apply the whole import in one transaction, and record it as one
undo step, so a failure leaves the graph unchanged and one undo reverses a successful import. Board documents
SHALL be part of the same transaction.

#### Scenario: Successful import

- **WHEN** a folder imports successfully
- **THEN** one undo restores the graph and every board document to its pre-import state

#### Scenario: A file cannot be read

- **WHEN** any page, journal, or board document is unreadable or not UTF-8
- **THEN** the import stops before writing, reports the file, and the graph is unchanged

#### Scenario: A write fails

- **WHEN** a write fails during the import
- **THEN** the transaction rolls back and the graph and boards are unchanged
