# Design

## Context

`lognotes-qt/src/backup.rs` owns copies: `daily()` writes `lognotes-<date>.db` through `VACUUM INTO`
at most once per open and calls `prune()`, which parses a copy's kind from its file name
(`lognotes-` with a `T` is manual, a date alone is daily, `pre-migration-` and `pre-restore-` are
safety copies) and keeps a fixed count per kind (7 daily, 7 manual, 3 of each safety kind). Removal is
best effort: `let _ = fs::remove_file(...)`. `restore_database()` saves a pre-restore copy, stages the
chosen file as `<live>.restoring`, and validates it only by opening it through
`Store::open_with_migration_backup()`, which also migrates an older copy before the swap.
`Restore::apply()` then removes the live file and sidecars and renames the staged copy into place.
`journal.rs` opens the store, writes the daily copy, then prunes the materialised image cache before
the first snapshot.

The store (`lognotes-core/src/store.rs`) sets `journal_mode = WAL` and `foreign_keys = ON` but no
`auto_vacuum`, so SQLite's freelist keeps freed pages for reuse while the file stays at its high-water
mark. The measured cost at the study's scale: a full `VACUUM` took 0.64 s and took a 217 MB file with
half its assets deleted down to 110 MB.

`lognotes-qt/src/images.rs` materialises each stored image into `cache/assets/<hash>.<ext>` the first
time a block draws it. The cache is under the app data directory because work screenshots are not
scratch data to scatter; it is still derived data. `ImageCache::prune()` runs once at startup and
removes only files whose asset is gone from the store. Settings (`SettingsPage.qml`) already lists
backups with each copy's size (`bytes` from `backups_json()`), path, kind label and Restore button.

The design constraints carried from the review on issues #89–#92:

- Only daily and weekly copies may be evicted by the byte ceiling; manual, pre-migration and
  pre-restore copies are protected (decision on #89).
- Shrinking must never run after a failed or unverified backup: a bad backup plus a vacuum could
  destroy the only good state.
- The prune freeze caused by a corrupt backup must survive restarts and clear only when a later backup
  is written and passes its check.
- The restore check belongs in the restore path before `Restore::apply()` touches live files, not only
  in a confirmation dialog.
- Settings totals must measure the same bytes the ceiling evaluates, and updates must not block the
  window.

## Decisions

### Retention: one daily series, tiered by age, plus a folder ceiling

Daily copies stay one file per day, named as today (`lognotes-YYYY-MM-DD.db`). No extra file is
written for a week. `prune()` keeps the newest seven daily copies individually, then keeps the newest
remaining daily copy of each of the preceding three ISO weeks and removes the other older daily copies.
Bucketing by ISO week (not "every seventh file") means a missed day never turns a sparse week into a
hole or keeps a stale run of consecutive files; with daily use ten daily copies survive.

The folder swap is explicit: `prune()` receives the byte ceiling (a default constant, ~4 GB) and first
applies the age tiers, then, if the folder total still exceeds the ceiling, removes the oldest daily
copy — never the newest daily copy — until it fits. Manual, pre-migration and pre-restore copies are
not candidates for the ceiling; they are removed only by their existing count limits. Total bytes
count every regular file in the backups folder, including leftover temporary files from an interrupted
write, so the ceiling cannot be defeated by leftovers. A removal that fails is returned to the caller
and logged; pruning still continues with the remaining candidates so one stuck file cannot freeze
every other removal.

`CopyKind` gains `Weekly`. The kind comes from one classification function that applies the same rule
as pruning (newest seven daily copies are `Daily`, older kept daily copies are `Weekly`; safety and
manual kinds as before), so the Settings label reads the kind and never inspects the file name in QML.

Why not `auto_vacuum` / week files / per-kind ceilings: considered below and rejected as more moving
parts for the same result.

### Vacuum: plain `VACUUM` after a verified daily backup

`Store` gains a call that asks SQLite for `freelist_count` and `page_count` and runs `VACUUM` when
`freelist_count` exceeds one fifth of `page_count`. The startup path in `journal.rs` calls it right
after a daily backup has been written and passed its check, before the first snapshot, and only then.
The threshold check is pure and unit-tested at the boundary; a vacuum failure is logged and does not
stop the notes from opening.

Why not `auto_vacuum = INCREMENTAL`: switching requires a one-time full `VACUUM` outside a migration
transaction, an exclusive lock, transient roughly 2× disk space, and permanent write-path changes —
to recover the same space sub-second at expected scale. Plain `VACUUM` fails soft at open and touches
nothing while the app is in use.

### Integrity: check the copy being trusted, freeze by a persistent marker

`backup.rs` checks the newly written daily copy with `PRAGMA quick_check` before it is kept as the
day's copy. A passing check is the default state. A failure writes a small marker file in the backups
folder (naming the failed copy), so the frozen state survives restarts without a schema change or a
new setting, and Settings can find it when it opens. While the marker exists, `prune()` skips removing
older copies (the ceiling and count tiers both wait) but new backups are still written so recovery can
move forward. A later daily backup that passes removes the marker and normal pruning resumes; the
failed copy itself stays listed as `failed check` with Restore disabled rather than being deleted, so
the warning has a target and the evidence is kept.

`restore_database()` runs `quick_check` on the staged copy after it is copied and before it is opened
or swapped in; a failure deletes the staged file and returns an error that leaves the live database
untouched. Opening the staged file still migrates an older backup after the check passes.

Cost: `quick_check` reads every page, so it runs at the speed of the disk on the freshly written copy
and on the chosen restore copy only — not on every startup over all backups and not on the live file.
The call is made with the check inside the same step as backup/restore so the window never queries
SQLite off its thread; the startup cost is measured at the ~750 MB study size and noted in the PR.

### Disk use in Settings: sizes where the paths already are

Settings gains fields on the bridge, computed when Settings opens (and when the backups list is
refreshed after a manual backup, restore, or prune):

- DATA: `Images <count> · <size>` from stored assets and their BLOB bytes, and `Cache <size>` measured
  from `cache/assets/`, with a note that the cache is regenerable.
- BACKUPS: `<count> copies · <total>` above the existing list, using the same size formatter as the
  per-copy rows, and a short line explaining what is kept (seven daily plus three weekly, thirty days)
  and that the byte ceiling removes only daily/weekly copies. Each row keeps its kind label from the
  classified `CopyKind` (now including `Weekly`), so weekly copies are labelled beside daily, manual,
  pre-migration and pre-restore.
- While a quick-check warning stands, BACKUPS shows a persistent, non-dismissable warning block
  (icon, title, one sentence naming the affected copy, that pruning is frozen while backups still run,
  the last known good copy, and `Back up now` / `Open folder` actions), a marker beside the Settings
  control on other screens, and a startup note; no modal dialog. The failed copy is labelled
  `failed check` with Restore disabled. Restore shows `Checking the backup…` before completion and a
  rejection message that says nothing changed when the check fails.
- Totals measure the same bytes as the ceiling (all regular files in the backups folder, leftovers
  included) so the number Settings shows is the number the ceiling enforces. Computation is bounded
  directory metadata plus the store's own aggregate reads, refreshed without waiting on a busy store.

No placeholders: a value that cannot be read shows nothing or a short "unavailable" rather than `0 MB`.

### Cache cap: oldest first after the existing pruner

`ImageCache::prune()` keeps its orphan sweep (files whose asset is gone) and then, if the remaining
files total more than the ~200 MB cap, removes cache files oldest-modified first until the total fits.
The same size pass runs after a new file is materialised so a long session cannot grow the cache past
the cap. A file is never removed while a preview or pending payload references it, and only files
whose asset is confirmed in the store are removed by the size pass, so every removed file regenerates
on demand. The pass is best effort and tolerates concurrent/absent files on Windows.

## Risks

- `quick_check` on every startup's new daily copy adds disk-read latency at large database sizes.
  Measured at the study size; if the measured startup delay is visible, the check can move off the
  opening path in a later change without changing the contract, which only requires that a daily
  backup is checked before it is trusted.
- The persistent failure marker is a file in the backups folder; a user deleting it by hand clears
  the freeze. Acceptable for a local single-user app, and the warning explains why pruning stopped.
- A byte ceiling with protected manual/safety copies means a user with many large manual copies can
  exceed the ceiling no matter what daily pruning does; Settings now shows the total so it is visible.
- Vacuuming rewrites the database file; the startup order (only after a successful verified daily
  backup) is what guarantees there is always a good copy to restore.
- `CopyKind::Weekly` changes the backup list labels and the JSON the Settings page consumes; tests
  in `backup.rs` and the Settings page must cover the new kind beside existing ones.
- Docs to move with the change: `lognotes-core/SPEC.md` (freelist threshold and vacuum), `lognotes-qt/SPEC.md`
  (retention, quick_check, cache cap, Settings rows), `architecture.md` if it describes backups, and
  the delta to `note-storage` on archive.
