# whiteboard-portability Specification

## Purpose
Moves a board through export, import, and backup without pretending a canvas is Markdown. The board's own
notes survive as blocks; its layout and board-only annotations are named as lost.

## Requirements

### Requirement: Export keeps a board's own blocks and marks the page

Exporting a graph SHALL write a board page's owned blocks as normal Markdown and SHALL write a marker that
identifies the page as a board. Export SHALL NOT write portal cards, shapes, edges, edge labels, or node
positions.

#### Scenario: Export a board

- **WHEN** the user exports a graph that contains a board named `Auth flow`
- **THEN** `pages/Auth flow.md` contains the board's owned blocks and a board marker, and contains no
  portal cards, shapes, edges, or positions

#### Scenario: Portal source is on another page

- **WHEN** a board has a portal card to a block on `Project Alpha`
- **THEN** `pages/Project Alpha.md` exports that block once, and the board file does not copy it

### Requirement: Export warns that the canvas is not in the folder

The export confirmation SHALL say that board layout, portal cards, shapes, and edge labels stay in
LogNotes and are not in the Markdown folder.

#### Scenario: Canvas loss warning

- **WHEN** the user confirms an export of a graph with a board
- **THEN** the confirmation names the board parts that the folder will not carry

### Requirement: Import recognises a board marker before parsing bullets

Import SHALL read the raw page file for the board marker before the block parser runs, because the parser
drops non-bullet lines. A marked page SHALL become a board; an unmarked page SHALL stay a page.

#### Scenario: Marked page

- **WHEN** an imported page file contains the board marker and owned blocks
- **THEN** the page becomes a board with its owned blocks as cards

#### Scenario: Unmarked page

- **WHEN** an imported page file has no marker
- **THEN** the page imports as an ordinary page

#### Scenario: Marker with no blocks

- **WHEN** an imported page file contains the marker and no blocks
- **THEN** the page becomes a board with an empty canvas

### Requirement: Import preserves board-only canvas data

Importing a board page SHALL replace its owned blocks and SHALL leave existing portal cards, shapes, and
the positions of nodes that survive untouched. An edge attached to an owned block that the import replaces
SHALL be removed with that block, and one undo SHALL restore it. A portal to a block that is not in the
imported graph SHALL be detached, not deleted.

#### Scenario: Re-import a board

- **WHEN** the user imports a board page into a graph that already has that board with portal cards and
  shapes
- **THEN** the owned blocks are replaced, the portal cards, shapes, and positions of surviving nodes
  remain, and edges to replaced owned blocks return with one undo

#### Scenario: Missing portal source

- **WHEN** an imported board has a portal card whose source block is absent
- **THEN** the card is detached and offers Relink and Remove

### Requirement: Backup and restore include boards

A backup SHALL contain the board, its nodes, and its edges, because they live in the same SQLite file.
Restoring a backup SHALL restore the board with the notes.

#### Scenario: Backup and restore

- **WHEN** the user restores a backup taken after a board was created
- **THEN** the board, its positions, and its edges are present after the restore

### Requirement: A board marker in a journal file is ignored

A journal day SHALL NOT become a board. If a journal file carries the marker, import SHALL ignore the
marker and import the day as a journal day.

#### Scenario: Hand-edited journal

- **WHEN** a file under `journals/` contains the board marker
- **THEN** the day imports as a journal day and the marker is dropped
