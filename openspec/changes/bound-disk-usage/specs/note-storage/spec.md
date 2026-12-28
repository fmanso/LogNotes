# note-storage Specification — Delta

## MODIFIED Requirements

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

## ADDED Requirements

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
