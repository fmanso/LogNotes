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
Daily, manual, pre-migration, and pre-restore copies SHALL each have their own retention rule, so one
kind cannot evict another. Daily copies SHALL cover thirty days: the seven newest daily copies are kept
individually, and of the older daily copies the newest copy of each of the preceding three ISO weeks is
kept as that week's representative; older daily copies beyond those are removed. The backups folder
SHALL have a total byte ceiling (`~4 GB` by default) that removes the oldest daily and weekly copies,
one at a time, until the folder fits — never the newest daily copy. The ceiling SHALL NOT remove
manual, pre-migration, or pre-restore copies; those are removed only by their own count limits (seven
manual, three of each safety kind). The folder total SHALL count every regular file in the backups
folder, including leftover temporary files. A copy that cannot be removed SHALL be reported, and
pruning SHALL continue with the remaining candidates. While a backup failure warning stands (see
*Backup integrity* requirements), pruning SHALL NOT remove older copies.

#### Scenario: Daily retention
- **WHEN** daily copies exist for more than thirty days
- **THEN** the seven newest daily copies and the newest daily copy of each of the preceding three ISO
  weeks are kept, and older daily copies are removed

#### Scenario: Weekly representatives survive missed days
- **WHEN** an older week has daily copies on only two days
- **THEN** the newest copy of that week is kept, and no assumption of seven consecutive files is made

#### Scenario: Byte ceiling prunes oldest daily first
- **WHEN** the backups folder exceeds the byte ceiling after the daily copy is written
- **THEN** the oldest daily and weekly copies are removed until the folder fits, and the newest daily
  copy remains

#### Scenario: Manual and safety copies are protected from the ceiling
- **WHEN** the backups folder exceeds the byte ceiling while manual, pre-migration, or pre-restore
  copies exist
- **THEN** none of those copies is removed by the ceiling; only daily and weekly copies are evicted,
  and the protected kinds still follow only their own count limits

#### Scenario: Manual retention is independent
- **WHEN** many manual copies are written
- **THEN** daily and safety copies are not removed to make room

#### Scenario: Safety retention
- **WHEN** more than three pre-migration or pre-restore copies exist
- **THEN** the newest three of each kind are kept

#### Scenario: Leftover temporary files count toward the ceiling
- **WHEN** a temporary or leftover file sits in the backups folder
- **THEN** its bytes count toward the folder total the ceiling compares

#### Scenario: A copy that cannot be removed is reported
- **WHEN** pruning cannot remove one of the copies it selected
- **THEN** the app reports the failure and continues pruning the remaining candidates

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

### Requirement: Backups are verified before they are trusted
The app SHALL run `PRAGMA quick_check` on each freshly written daily backup before keeping it, and on
the staged copy before a restore replaces the live database. A restore whose staged copy fails the
check SHALL be refused before any live file is touched. A daily backup that fails SHALL trigger the
failure warning and prune freeze of the next requirement.

#### Scenario: Daily backup passes its check
- **WHEN** the daily backup is written and passes `quick_check`
- **THEN** the copy is kept and listed normally, and pruning proceeds

#### Scenario: Restore checks before touching live files
- **WHEN** the user restores a backup
- **THEN** the staged copy is checked with `quick_check` before the live database is replaced, and the
  app reports that it is checking the backup before it finishes

#### Scenario: Restore of a corrupt backup
- **WHEN** the staged copy of the chosen backup fails `quick_check`
- **THEN** the restore is refused, the live database is unchanged, and the app says nothing changed

### Requirement: A failed backup check freezes pruning across restarts
When a daily backup fails `quick_check`, the app SHALL freeze pruning of older backups, keep the
failed copy listed, and keep writing new backups. The freeze SHALL survive restarts. Only a later
daily backup that passes its check SHALL clear the freeze; a fresh backup that fails or is unchecked
SHALL NOT.

#### Scenario: Daily backup fails its check
- **WHEN** the daily backup fails `quick_check`
- **THEN** older backups are not pruned and the failed copy stays listed

#### Scenario: The freeze survives a restart
- **WHEN** the app restarts while the warning stands
- **THEN** older backups are still not pruned

#### Scenario: A later good backup lifts the freeze
- **WHEN** a later daily backup passes `quick_check`
- **THEN** normal pruning resumes while the failed copy stays listed

### Requirement: A failed backup check is shown in Settings and at startup
While a backup check failure stands, Settings SHALL show a persistent, non-dismissable warning naming
the affected copy and offering Back up now and Open folder. A marker SHALL appear beside the Settings
control on other screens and a note at startup, without a modal dialog. The failed copy SHALL be marked
`failed check` with Restore disabled.

#### Scenario: Daily backup fails its check
- **WHEN** the daily backup fails `quick_check`
- **THEN** Settings shows a persistent warning naming the copy, and the copy is marked `failed check`
  with Restore disabled

#### Scenario: The warning leaves Settings
- **WHEN** the user is on a page other than Settings while the warning stands
- **THEN** a marker appears beside the Settings control and a note appears at startup

### Requirement: The database file shrinks after deletions
Opening the store SHALL check the database freelist after the day's backup has been written and
verified successfully. When freelist pages exceed one fifth of the database pages, the app SHALL run
`VACUUM` before the first snapshot so the file shrinks on disk. It SHALL NOT vacuum below or at that
threshold, after a failed or unverified backup, or after a backup that was not written. The vacuum
SHALL preserve the graph and SHALL NOT run mid-session.

#### Scenario: Deleting many assets shrinks the file after restart
- **WHEN** a large share of stored assets is deleted and the app restarts after a successful verified
  backup
- **THEN** the database file is smaller after opening and the remaining notes and assets are intact

#### Scenario: A small freelist is left alone
- **WHEN** the freelist is at or below one fifth of the database pages
- **THEN** no vacuum runs on startup

#### Scenario: No vacuum after a failed backup
- **WHEN** the day's backup fails or cannot be verified
- **THEN** no vacuum runs, so a good database is not rewritten without a verified copy

### Requirement: Settings shows storage use
Settings SHALL show the stored image count and total bytes, the materialisation cache size, and the
backup count and total bytes. The backup total SHALL measure the same bytes as the retention ceiling.
Settings SHALL explain what backup retention keeps and that the ceiling removes only daily and weekly
copies. Sizes SHALL refresh when Settings opens and after a backup or restore, without blocking the
window; an unreadable value SHALL NOT be shown as zero.

#### Scenario: Settings shows disk use
- **WHEN** the user opens Settings
- **THEN** DATA shows the stored image count and size and the cache size marked regenerable, and
  BACKUPS shows the copy count and total size above the per-copy list

#### Scenario: Totals match what the ceiling measures
- **WHEN** Settings computes the backup total
- **THEN** it counts every regular file in the backups folder, including leftovers, as the ceiling does

#### Scenario: Refreshes do not block the window
- **WHEN** sizes are recomputed on opening Settings or after a backup
- **THEN** the window stays responsive, and an unreadable size shows no number rather than zero

### Requirement: Backup rows show their kind and state
Each backup row SHALL show the copy's kind, size, and state using the same size format as the backup
total. The kind label SHALL come from the app's copy kind, so weekly copies are labelled `weekly`
beside `daily`, `manual`, `pre-migration`, and `pre-restore`. A copy that failed its check SHALL be
labelled `failed check` and its Restore action disabled.

#### Scenario: Weekly copies carry their kind
- **WHEN** a daily copy survives as its week's representative
- **THEN** its row is labelled `weekly` from its kind, beside `daily`, `manual`, `pre-migration`, and
  `pre-restore` rows

#### Scenario: A copy that failed its check is marked
- **WHEN** a copy failed `quick_check`
- **THEN** its row shows `failed check` and its Restore action is disabled

### Requirement: The materialisation cache is bounded
The derived cache under `cache/assets/` SHALL be kept within a total byte cap (about 200 MB by
default). Pruning SHALL run at startup and after a new image is materialised, removing cache files
oldest first until the total fits. It SHALL remove only files whose asset is still stored in the
database and that no visible preview or pending payload references, so every removed file regenerates
on demand. The existing sweep of files whose asset is gone SHALL remain.

#### Scenario: Cache above the cap is pruned oldest first
- **WHEN** the cache files exceed the cap
- **THEN** the oldest files whose asset is stored and that are not in use are removed until the total
  fits

#### Scenario: Cache under the cap is left alone
- **WHEN** the cache total is at or below the cap
- **THEN** no cache file is removed

#### Scenario: A file in use is never pruned
- **WHEN** a cache file is referenced by a visible preview or a pending payload
- **THEN** the cap does not remove that file

#### Scenario: A file whose asset is gone is swept
- **WHEN** a cache file's asset is no longer in the database
- **THEN** the startup sweep removes it and the cap never keeps it

### Requirement: Schema v9 stores image assets in the database
Schema v9 SHALL add an `asset` table keyed by the SHA-256 of the image bytes, holding the MIME type,
pixel width and height, and the bytes, plus a derived `block_asset` table refreshed
on every content write. It SHALL also add a derived `block.search_text` projection —
image references replaced by their alt text — and point the full-text index at it, so a hash is never
searchable. Image bytes SHALL live only in the database: a backup copy SHALL carry them.

#### Scenario: A version 8 database upgrades

- **WHEN** a version 8 database is opened
- **THEN** it reaches version 9 with its pages, blocks, links, boards, and settings intact, and the asset
  tables exist and are empty

#### Scenario: Backup carries the images

- **WHEN** a graph with images is backed up and the backup is restored
- **THEN** every block draws its images from the restored file alone

#### Scenario: The derived table follows the text

- **WHEN** a block's reference is edited to name a different stored image
- **THEN** `block_asset` names the new image for that block and no longer names the old one
