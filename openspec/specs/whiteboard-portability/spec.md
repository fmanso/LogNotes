# whiteboard-portability Specification

## Purpose

Moves a board through export, import, and backup without pretending a canvas is Markdown. Its cards point
at blocks that live on pages and days, and its Excalidraw document travels beside the page as a file the
Markdown reader ignores.

## Requirements

### Requirement: Export marks a board page and writes its document

Exporting a graph SHALL write a `whiteboard:: true` marker on a board page and SHALL write the board's
Excalidraw document beside it. A board page holds no blocks, so its page file carries no bullets. The
document SHALL carry the shapes, arrows, text, sticky notes, and block cards.

#### Scenario: Export a board

- **WHEN** the user exports a graph that contains a board named `Auth flow`
- **THEN** `pages/Auth flow.md` carries the marker and no blocks, and `boards/Auth flow.excalidraw`
  carries the canvas document

#### Scenario: Portal source is on another page

- **WHEN** a board has a card to a block on `Project Alpha`
- **THEN** `pages/Project Alpha.md` exports that block once, and the board file does not copy it

### Requirement: Export warns that the canvas is not in the folder

The export confirmation SHALL say that block cards are local references and may show `Missing block` when
the folder is imported into a different graph. Shapes, arrows, and other canvas content travel in the board
document.

#### Scenario: Canvas loss warning

- **WHEN** the user confirms an export of a graph with a board
- **THEN** the confirmation names the block-reference caveat and does not claim the canvas is lost

### Requirement: Import refuses a marked file with bullets

Import SHALL read the raw page file for the board marker before the block parser runs. A marked page with
no bullets SHALL become a board; its `boards/<name>.excalidraw` document SHALL be read when present, or the
board opens empty when it is not. A marked file that carries at least one bullet SHALL be refused with
`BlockOnBoard`, naming the file relative to the imported folder with `/` separators and saying to remove the
bullets or import it as a plain page. One refused file SHALL reject the whole folder: no page, block, or
board row SHALL be written. An unmarked page SHALL stay a page and import its bullets normally.

#### Scenario: Marked page

- **WHEN** an imported page file contains the marker, no bullets, and a board document exists
- **THEN** the page becomes a board with its document

#### Scenario: Unmarked page

- **WHEN** an imported page file has no marker
- **THEN** the page imports as an ordinary page

#### Scenario: Marker with no blocks

- **WHEN** a marked page has no board document file
- **THEN** the page becomes a board with an empty document

#### Scenario: Marked file with bullets

- **WHEN** an imported page file carries the marker and at least one bullet
- **THEN** the import is refused with `BlockOnBoard` naming the folder-relative file and saying to remove
  the bullets or import it as a plain page

#### Scenario: Rejected folder

- **WHEN** one file in a folder is a marked file with bullets, beside valid pages and boards
- **THEN** the whole import is refused, nothing is written, and the error names the bad file

### Requirement: Import preserves board-only canvas data

Importing a board page SHALL replace its document with the imported one. A block card whose block id is not
in the imported graph SHALL show `Missing block` and offer Relink or Remove. The drawing itself SHALL
survive.

#### Scenario: Re-import a board

- **WHEN** the user imports a board page into a graph that already has that board
- **THEN** the document is replaced and the imported shapes and arrows are shown

#### Scenario: Missing portal source

- **WHEN** an imported board references a block that is absent from the graph
- **THEN** the card shows `Missing block` and the rest of the canvas is intact

### Requirement: Backup and restore include boards

A backup SHALL contain every board document, because it lives in the same SQLite file. Restoring a backup
SHALL restore the boards with the notes.

#### Scenario: Backup and restore

- **WHEN** the user restores a backup taken after a board was created
- **THEN** the board and its document are present after the restore

### Requirement: Board documents travel beside the Markdown

Export SHALL write each board as `boards/<name>.excalidraw`, using the same path escaping as page files. The
`pages/` and `journals/` folders SHALL remain the Logseq 0.x shape; the `boards/` folder is an extra that
Logseq ignores.

#### Scenario: File name

- **WHEN** a board is named `a/b:c`
- **THEN** its document is `boards/a%2Fb%3Ac.excalidraw` and the name survives a round trip

#### Scenario: Logseq shape preserved

- **WHEN** the folder is opened by Logseq 0.x
- **THEN** every page and journal day is readable and the `boards/` folder is ignored

### Requirement: Import reads board documents atomically

Import SHALL read every board document before writing. A board document SHALL be applied in the same
transaction as the page import, so a failed import leaves the previous board documents untouched.

#### Scenario: Board document import

- **WHEN** a folder with `boards/Auth flow.excalidraw` imports successfully
- **THEN** the board shows the imported document and one undo restores the previous one

#### Scenario: Unreadable document

- **WHEN** a board document file is unreadable or not valid JSON
- **THEN** the import stops before writing, names the file, and the graph and boards are unchanged

### Requirement: A board document round-trips within LogNotes

Exporting and importing the same graph SHALL restore the board document byte-for-byte, and block cards SHALL
stay attached when the block ids still exist.

#### Scenario: Same graph round trip

- **WHEN** a graph with a board is exported and imported into an empty graph that preserves block ids
- **THEN** the board's shapes, arrows, text, and block cards are the same

#### Scenario: Different graph

- **WHEN** the board is imported into a graph where block ids differ
- **THEN** the drawing survives and the block cards show `Missing block` until relinked

### Requirement: A board marker in a journal file is ignored

A journal day SHALL NOT become a board. If a journal file carries the marker, import SHALL ignore the
marker and import the day as a journal day.

#### Scenario: Hand-edited journal

- **WHEN** a file under `journals/` contains the board marker
- **THEN** the day imports as a journal day and the marker is dropped
