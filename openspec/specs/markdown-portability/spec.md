# markdown-portability Specification

## Purpose

Moves a whole graph between the database and the Markdown folder Logseq 0.x reads, without losing notes or leaving a half-finished import.

## Requirements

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

### Requirement: Export asks before replacing a folder's notes
When the destination already holds `pages/` or `journals/` notes, export SHALL ask for confirmation before writing.

#### Scenario: Non-empty destination
- **WHEN** the chosen folder already holds notes
- **THEN** the app asks before exporting

#### Scenario: Export declined
- **WHEN** the user declines the confirmation
- **THEN** no files are written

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

### Requirement: Import is one atomic action
Import SHALL read every file before writing, apply the whole import in one transaction, and record it as one undo step, so a failure leaves the graph unchanged and one undo reverses a successful import. Board documents SHALL be part of the same transaction.

#### Scenario: Successful import
- **WHEN** a folder imports successfully
- **THEN** one undo restores the graph and every board document to its pre-import state

#### Scenario: A file cannot be read
- **WHEN** any page, journal, or board document is unreadable or not UTF-8
- **THEN** the import stops before writing, reports the file, and the graph is unchanged

#### Scenario: Rejected folder
- **WHEN** a folder holds a marked page file with bullets beside valid pages and boards
- **THEN** the import stops before writing, names the file, and the graph is unchanged

#### Scenario: A write fails
- **WHEN** a write fails during the import
- **THEN** the transaction rolls back and the graph and boards are unchanged

### Requirement: Import mode is explicit
The user SHALL choose between merging into the pages and days the folder names and replacing all notes. Neither mode SHALL silently append duplicates.

#### Scenario: Merge
- **WHEN** the user imports with merge and a named page already exists
- **THEN** that page's blocks are replaced by the folder's blocks, pages the folder does not name are untouched, and importing the same folder again leaves the same graph

#### Scenario: Replace all
- **WHEN** the user imports with replace all
- **THEN** every block is cleared before the folder is written, and pages the folder does not name remain but hold no blocks

#### Scenario: Cancel
- **WHEN** the user cancels the mode choice
- **THEN** nothing is read or written

### Requirement: Import and export report what moved
The app SHALL report how many pages, days, blocks, and images an import or export moved, and how many
referenced images were missing or refused. An error SHALL name the file or folder that caused it.

#### Scenario: Success note

- **WHEN** an import or export succeeds
- **THEN** the settings page shows the counts, images included

#### Scenario: Failure note

- **WHEN** an import or export fails
- **THEN** the note names the failing file or folder and the app's notes stay open

#### Scenario: Missing images are in the counts

- **WHEN** an import moves three images and one referenced file is missing
- **THEN** the success note reports three images moved and one missing

### Requirement: Remote days travel in the Markdown

Export SHALL write the day mode as the first line of a journal day's file, before its bullets, in one
`remote-work::` property: a done remote day (today or earlier) as `remote-work:: true`, a done office day
as `remote-work:: office`, a planned future remote day as `remote-work:: remote planned`, and a planned
future office day as `remote-work:: office planned`. A day with no saved mode's file SHALL carry no such line.
A day with a mode but no page row — a planned day never written — SHALL export as a property-only file, so
the plan survives the round trip. Import SHALL read that line before the block parser runs and SHALL accept
`true`, `remote`, and `office`, each with or without a trailing ` planned`, mapping them onto the one mode
for the file's date; a file without the line SHALL import as no saved mode (office by default; unmarked for
forecast purposes). The mode SHALL be applied in the
same transaction and undo step as the day's blocks.

#### Scenario: Export a remote day

- **WHEN** a journal day up to today is marked remote and the graph is exported
- **THEN** `journals/YYYY_MM_DD.md` starts with `remote-work:: true` and keeps its bullets

#### Scenario: Export an office day

- **WHEN** a journal day up to today is marked office and the graph is exported
- **THEN** `journals/YYYY_MM_DD.md` starts with `remote-work:: office` and keeps its bullets

#### Scenario: Export a planned future day

- **WHEN** a future day is marked remote, written or not, and the graph is exported
- **THEN** `journals/YYYY_MM_DD.md` starts with `remote-work:: remote planned`

#### Scenario: Export a day with no saved mode

- **WHEN** a journal day has no saved mode
- **THEN** its file carries no `remote-work` line

#### Scenario: Import a remote day

- **WHEN** a journal file starts with `remote-work:: true`
- **THEN** the day imports as remote with its blocks

#### Scenario: Import an office day

- **WHEN** a journal file starts with `remote-work:: office`
- **THEN** the day imports as office with its blocks

#### Scenario: Import a planned day

- **WHEN** a journal file starts with `remote-work:: office planned`
- **THEN** the day imports as office with its blocks

#### Scenario: Import the legacy true

- **WHEN** a folder written by an older build starts a journal file with `remote-work:: true`
- **THEN** the day imports as remote, exactly as a planned or done remote day does

#### Scenario: An absent property is no saved mode

- **WHEN** a journal file has no `remote-work` line
- **THEN** the day imports as no saved mode (office by default; unmarked for forecast purposes)

#### Scenario: One undo

- **WHEN** an import changes the remote flags and the user presses undo once
- **THEN** the previous flags and the previous blocks return together

### Requirement: Export writes images in an assets folder
Export SHALL write every referenced image under `assets/<hash>.<ext>`, the extension from its stored
MIME type, and SHALL rewrite each `asset:<hash>` reference to `../assets/<hash>.<ext>` in pages and
journals. Unreferenced images SHALL NOT be exported. A reference whose hash names no stored image SHALL
be written unchanged and counted in the export report.

#### Scenario: Export writes the assets folder

- **WHEN** a graph whose blocks carry two images is exported
- **THEN** `assets/` holds both files, the notes reference `../assets/<hash>.<ext>`, and Logseq 0.x
  resolves them

#### Scenario: Export with a dangling reference

- **WHEN** a block references a hash that is not stored and the graph is exported
- **THEN** the reference is written unchanged, no file is invented for it, and the report counts it

### Requirement: Import reads images from an assets folder
Import SHALL read `../assets/<file>` references (and the `./assets/` and `assets/` spellings), store
the file's bytes through the same validation as a paste, and rewrite the reference to `asset:<hash>`. A
referenced file that is missing or refused SHALL keep its original text, SHALL be counted in the import
report, and SHALL NOT fail the folder.

#### Scenario: Round trip restores the same images

- **WHEN** an exported folder is imported into an empty graph
- **THEN** the blocks reference the same hashes and draw the same images

#### Scenario: A Logseq folder with assets imports

- **WHEN** a Logseq 0.x folder references `../assets/screenshot.png` and the file exists
- **THEN** the image is stored, the reference becomes `asset:<hash>`, and the alt text survives

#### Scenario: A missing asset file is reported, not fatal

- **WHEN** a note references `../assets/gone.png` and no such file exists
- **THEN** the folder imports, the reference text is kept, and the report counts the missing image
