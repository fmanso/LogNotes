# Proposal

## Why

Block images now live in the database (`add-block-images`), so the live file and every copy of it grow
with the notes. A synthetic five-year study (25,000 blocks, 700 images around 300 KB each, 217 MB of
assets) showed query and full-text performance unaffected, but disk multiplied: the database reaches
about 750 MB, seven daily backups alone about 5.3 GB, on top of manual, pre-migration and pre-restore
copies and the materialisation cache that duplicates every drawn image as a loose file. Today retention
counts copies only (7 daily, 7 manual, 3 pre-migration, 3 pre-restore), the file never shrinks after
deleting images because freed pages stay in the freelist, nothing checks that a backup is readable
beyond opening it, and none of this growth is visible until the disk is full.

## What Changes

- **Backup retention covers thirty days with at most ten daily copies.** The newest seven daily copies
  are kept individually; the newest daily copy of each of the preceding three ISO weeks is kept as that
  week's representative. A default ~4 GB byte ceiling for the backups folder prunes the oldest daily and
  weekly copies when exceeded — never the newest daily copy, and never manual, pre-migration or
  pre-restore copies, which keep their own count limits. Leftover temporary files count in the folder
  total, and a copy that cannot be removed is reported instead of silently ignored.
- **The database file shrinks after deletions.** Opening the store, after a successful verified daily
  backup, reclaims free pages with a plain `VACUUM` when the freelist holds more than a fifth of the
  database pages. Below the threshold, or after a failed or unverified backup, nothing is vacuumed.
  There is no schema change and no migration.
- **Backups are verified before they are trusted.** Each freshly written daily backup is checked with
  `PRAGMA quick_check` before it is kept. A failure shows a persistent warning in Settings naming the
  affected copy, marks it `failed check` with Restore disabled, and freezes pruning of older backups
  across restarts until a later backup passes. Restoring checks the staged copy before the live files
  are touched and refuses a corrupt backup, leaving the notes unchanged.
- **Disk use is visible and the cache is bounded.** Settings shows stored images (count and bytes), the
  cache size marked regenerable, and the backup count and total beside per-copy rows, with the backup
  kind label coming from the copy's kind. The materialisation cache gains a ~200 MB cap, pruned oldest
  first at startup and after materialising, never removing a file a preview or pending payload uses or
  one whose asset is not in the store.

## Out of scope

- Moving image bytes out of SQLite, per-asset backup files, or compressing backups.
- User-configurable retention, byte ceiling or cache cap; the values are defaults in code.
- Running `quick_check` over every existing backup at startup or over the live database.
- Vacuuming mid-session, on a timer, or on every open below the threshold.
- A full storage-management screen, charts, or per-page image sizes.
