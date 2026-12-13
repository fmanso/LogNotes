# note-storage Specification

## Purpose

Keeps the notes in one SQLite file that can be found, upgraded, copied, and restored without losing the graph.

## Requirements

### Requirement: The database lives in local application data
On Windows the live database and its backups SHALL live under `%LOCALAPPDATA%\LogNotes`. On Linux they SHALL live under `$XDG_DATA_HOME/lognotes`, or `~/.local/share/lognotes` when `XDG_DATA_HOME` is unset.

#### Scenario: Linux data location
- **WHEN** the app starts on Linux with `XDG_DATA_HOME` set
- **THEN** the database is `$XDG_DATA_HOME/lognotes/lognotes.db` and backups are in its `backups` folder

#### Scenario: Windows data location
- **WHEN** the app starts on Windows
- **THEN** the database is under `%LOCALAPPDATA%\LogNotes`, not roaming `%APPDATA%`

### Requirement: An existing Windows graph moves once to the local path
When the local Windows database does not exist but a graph exists under `%APPDATA%\LogNotes`, the app SHALL move the database, its SQLite sidecars, and the backups folder to the local path before opening the store.

#### Scenario: Existing roaming graph
- **WHEN** `%APPDATA%\LogNotes\lognotes.db` exists and `%LOCALAPPDATA%\LogNotes\lognotes.db` does not
- **THEN** the graph and its backups are moved, and the app opens the same notes from the local path

#### Scenario: Move fails
- **WHEN** the move cannot complete
- **THEN** the app reports an error naming both paths and does not start an empty graph

#### Scenario: Both locations hold a database
- **WHEN** both the roaming and local paths hold a database
- **THEN** the app uses the local one and leaves the roaming copy untouched

### Requirement: A board page cannot hold blocks

A page that has a row in `board` SHALL NOT accept a new block. The insert SHALL be refused with
`BlockOnBoard` naming the page and SHALL leave no block row. Deleting a block that an older graph left behind
SHALL still work, and undo SHALL restore it. Block search SHALL omit blocks whose page is a board, and the
result total SHALL not count them, so Ctrl+K and the board's block picker agree with the list. A board SHALL
remain findable as a page.

#### Scenario: Insert on a board

- **WHEN** a block insert names a page that has a board row
- **THEN** it is refused with `BlockOnBoard` naming the page and no block row is written

#### Scenario: Legacy block delete and undo

- **WHEN** an older graph has a block on a board page and the user deletes it
- **THEN** the delete succeeds and one undo restores the block

#### Scenario: Search over a board

- **WHEN** a legacy block lives on a board page
- **THEN** the block is absent from block search and the total, while the board is still found as a page

### Requirement: Schema upgrades are atomic
Each schema version step and its `user_version` update SHALL commit in one transaction, so a failed step leaves the database at the previous version and still usable.

#### Scenario: An older file upgrades
- **WHEN** a version 1 or version 2 database is opened
- **THEN** it reaches the current version with its pages, blocks, links, and settings intact

#### Scenario: A step fails
- **WHEN** a statement in the current step fails
- **THEN** that step's changes roll back, `user_version` stays at the previous version, and the app reports the error

#### Scenario: A newer schema
- **WHEN** the file's `user_version` is newer than the binary supports
- **THEN** the app refuses to open it and leaves the file untouched

### Requirement: An existing database is copied before upgrade
Before upgrading a database that already has a schema version, the app SHALL write a consistent pre-migration copy into the backups folder. If that copy cannot be written, the upgrade SHALL NOT run.

#### Scenario: Upgrade makes a copy
- **WHEN** a version 2 database is upgraded
- **THEN** a pre-migration copy that opens at version 2 exists in the backups folder, and the live file is current

#### Scenario: Copy cannot be written
- **WHEN** the backups folder cannot accept the copy
- **THEN** the app refuses to upgrade, reports why, and leaves the live database at its old version

#### Scenario: Fresh database
- **WHEN** the app creates a database for the first time
- **THEN** no pre-migration copy is required

### Requirement: A backup write never destroys the previous copy
Writing a backup SHALL prepare the new copy under a temporary name and only replace the target after the copy is complete. A failure SHALL leave the previous file in place.

#### Scenario: Successful backup
- **WHEN** a backup is written
- **THEN** the target is a complete SQLite database and no temporary file remains

#### Scenario: Failed backup
- **WHEN** the copy fails partway
- **THEN** the previous backup at that path is unchanged and the app reports the failure

### Requirement: A backup can be restored from the app
The app SHALL restore a chosen backup by saving the current database aside, replacing the live file, and reopening it. A failed restore SHALL leave the previous notes recoverable.

#### Scenario: Restore from settings
- **WHEN** the user restores a backup from Settings
- **THEN** the notes show the backup's contents and the pre-restore database is kept in the backups folder

#### Scenario: Restore after a failed open
- **WHEN** the database cannot be opened and the user restores a backup from the error screen
- **THEN** the backup is opened and the unopenable file is kept aside

#### Scenario: Restore fails
- **WHEN** the chosen file is not a usable database or the copy fails
- **THEN** the app reports the error and the previous notes remain available or recoverable

### Requirement: Backup retention is per kind
Daily, manual, pre-migration, and pre-restore copies SHALL each have their own retention limit, so one kind cannot evict another.

#### Scenario: Daily retention
- **WHEN** more than seven daily copies exist
- **THEN** the seven newest daily copies are kept and older ones are removed

#### Scenario: Manual retention is independent
- **WHEN** many manual copies are written
- **THEN** daily and safety copies are not removed to make room

#### Scenario: Safety retention
- **WHEN** more than three pre-migration or pre-restore copies exist
- **THEN** the newest three of each kind are kept

### Requirement: Schema v5 stores board documents

A version 4 database SHALL upgrade to version 5 in one transaction, after the existing pre-migration copy,
by adding a `document` column to `board` and dropping the `node` and `edge` tables. The `page`, `block`,
`block_link`, `block_fts`, and `setting` tables SHALL stay intact. Existing board rows SHALL open with an
empty document.

#### Scenario: Version 4 upgrades

- **WHEN** a version 4 database is opened by a build that supports version 5
- **THEN** it reaches version 5, every board has an empty document, and the node and edge tables are gone

#### Scenario: Version 3 goes through both steps

- **WHEN** a version 3 database is opened
- **THEN** it reaches version 5 with its pages, blocks, links, and settings intact

#### Scenario: A failed step

- **WHEN** a statement in the version 5 step fails
- **THEN** the step rolls back, `user_version` stays at 4, and the app reports the error

#### Scenario: Fresh database

- **WHEN** the app creates a database for the first time
- **THEN** it is created at version 5 with the board document column and no node or edge tables

### Requirement: Schema v6 stores the remote flag

A version 5 database SHALL upgrade to version 6 in one transaction, after the existing pre-migration copy,
by adding a `journal_day` table keyed by the date, with a binary `remote` flag whose default is not
remote. A date with no row SHALL be not remote. The `page`, `block`, `block_link`, `block_fts`, `setting`, and `board` tables SHALL stay intact.

#### Scenario: Version 5 upgrades

- **WHEN** a version 5 database is opened by a build that supports version 6
- **THEN** it reaches version 6 (and on through version 7 where that step applies), every date is not
  remote, and the existing notes are intact

#### Scenario: Version 3 and 4 go through every step

- **WHEN** a version 3 or version 4 database is opened
- **THEN** it reaches a supported version with its pages, blocks, links, settings, and board documents
  intact

#### Scenario: A failed step

- **WHEN** a statement in the version 6 step fails
- **THEN** the step rolls back, `user_version` stays at 5, and the app reports the error

#### Scenario: Fresh database

- **WHEN** the app creates a database for the first time
- **THEN** it is created at a supported version with the `journal_day` table present

### Requirement: Schema v7 stores the day mode

A version 6 database SHALL upgrade to version 7 in one transaction, after the existing pre-migration copy,
by replacing `journal_day.remote` (an integer flag) with one nullable `mode` column holding `remote` or
`office` — there SHALL be no redundant flag column beside it. A row with `remote` 1 SHALL migrate to the
remote mode and a row with `remote` 0 SHALL migrate to unclassified, so no marking is lost and none is
invented. A date with no row, or no mode, SHALL be unclassified. A binary that supports only version 6
opening a version 7 file SHALL refuse it as too new, as it refuses any newer schema. The other tables
SHALL stay intact.

#### Scenario: Version 6 upgrades

- **WHEN** a version 6 database holding a remote-marked day and an unmarked row is opened by a build that
  supports version 7
- **THEN** it reaches version 7, the marked day is remote, the other row is unclassified, and the existing
  notes are intact

#### Scenario: A failed step

- **WHEN** a statement in the version 7 step fails
- **THEN** the step rolls back, `user_version` stays at 6, and the app reports the error

#### Scenario: Fresh database

- **WHEN** the app creates a database for the first time
- **THEN** it is created at version 7 with the one nullable mode column and no integer flag
