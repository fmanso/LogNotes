# Tasks

## 1. Backup retention (#89)

- [ ] 1.1 `lognotes-qt/src/backup.rs`: `CopyKind::Weekly` and one classification function used by
      pruning and by `copies()` (newest seven daily copies are `Daily`, older kept daily copies are
      `Weekly`, safety and manual kinds as today). Tiered daily pruning: newest seven daily copies plus
      the newest copy of each of the preceding three ISO weeks, bucketed by ISO week so missed days
      don't create holes. Byte ceiling (~4 GB default) applied after the age tiers over all regular
      files in the backups folder, evicting only daily/weekly copies oldest first and never the newest
      daily copy; manual, pre-migration and pre-restore copies untouched by the ceiling. `prune()`
      returns/removes with failures reported and continues past them. Unit tests: thirty-day tier,
      sparse week, ceiling eviction, protected manual/safety copies, leftover file counted, failed
      removal reported and continuing.
- [ ] 1.2 Record the byte-ceiling decision on #89 (only daily/weekly evicted; manual/safety
      protected) and check it against the archived spec delta.

## 2. Vacuum (#90)

- [ ] 2.1 `lognotes-core/src/store.rs`: expose the freelist check (`freelist_count` vs `page_count`,
      threshold one fifth) and a `VACUUM` method run at open. `journal.rs` calls it before the first
      snapshot, only after the day's daily backup was written and passed its check; a failed backup
      or failed verification skips it. Vacuum failure is logged and does not stop the notes opening.
      Unit tests: threshold boundary (at/below leaves the file, above shrinks a file after bulk asset
      deletion), graph intact, no vacuum after a failed backup, WAL state preserved. (No schema
      change, no `auto_vacuum` migration.)
- [ ] 2.2 Update `lognotes-core/SPEC.md` for the freelist threshold and vacuum-at-open rule.

## 3. Backup integrity (#91)

- [ ] 3.1 `lognotes-qt/src/backup.rs`: run `PRAGMA quick_check` on the freshly written daily backup
      before keeping it, and on the staged copy in `restore_database()` after staging and before
      opening/migrating or swapping — a failed staged check deletes the staged file and returns an
      error leaving the live database and sidecars untouched. Persist a failure marker file in the
      backups folder naming the failed copy; while it exists `prune()` skips removing older copies
      (count tiers and ceiling) but new backups still write; a later daily copy that passes removes the
      marker. The failed copy stays listed as `failed check`. Unit tests: corrupt daily copy detected
      and freeze applied and persistent across a fresh `prune()`, later good copy lifts the freeze,
      restore refuses a corrupt staged copy without touching live files, restore warning message.
      Measure `quick_check` runtime at the ~750 MB synthetic size and report in the PR.
- [ ] 3.2 UI (frontend: true): Settings BACKUPS persistent, non-dismissable warning block (icon,
      title, one sentence naming the affected copy, pruning frozen while backups still run, last good
      copy, `Back up now` and `Open folder`), marker beside the Settings control on other screens, and
      a startup note; no modal dialog. Failed copy row labelled `failed check` with `Restore`
      disabled. Restore wait state `Checking the backup…` and a rejection dialog saying nothing
      changed. QML scenarios/livetest coverage of the warning and disabled Restore.
- [ ] 3.3 Update `lognotes-qt/SPEC.md` for backup verification, the persistent warning and restore
      checking.

## 4. Settings storage use and cache cap (#92)

- [ ] 4.1 Bridge (`journal.rs`): properties for stored image count and total BLOB bytes, cache size
      on disk, backup count and total bytes over every regular file in the backups folder (same bytes
      the ceiling counts), computed when Settings opens and after manual backup/restore, refreshed
      without blocking the window; unknown values never render as zero. Unit tests for the aggregates
      and that the backup total matches the ceiling measure.
- [ ] 4.2 UI (frontend: true): DATA shows `Images <count> · <size>` and `Cache <size>` with the
      regenerable hint; BACKUPS shows `<count> copies · <total>` above the list using the same size
      format and a line saying what retention keeps and that the ceiling removes only daily/weekly
      copies; kind labels read the classified `CopyKind` (`weekly` included). No new section or
      cards; empty/unavailable values show nothing or "unavailable". QML scenarios/screenshots
      updated.
- [ ] 4.3 `lognotes-qt/src/images.rs`: extend `ImageCache::prune()` with a size pass — after the
      orphan sweep, remove cache files oldest-modified first until the total is under the ~200 MB cap,
      only files whose asset is in the store and that no preview/pending payload uses; accept and
      prune when materialising a new file. Best effort on Windows. Unit tests for prune-by-size, under
      cap unchanged, referenced file kept, missing asset swept.
- [ ] 4.4 Update `lognotes-qt/SPEC.md` (Settings rows, cache cap) and `architecture.md` where it
      describes backups/cache.

## 5. Specs, docs and gates

- [ ] 5.1 Land the change under `openspec/changes/bound-disk-usage/`; apply the deltas to
      `note-storage` on archive.
- [ ] 5.2 Gates: `make lint`, `make test`, `make qml-diagnostics`, `make livetest`,
      `make spec-coverage` (new scenarios cited or added to `openspec/coverage-baseline.txt` as
      required), `openspec validate --strict`.

## Size and labels

- Size: **L** (four issues, mostly independent follow-ups sharing `backup.rs`'s prune path; suggested
  ship order #89 → #91 → #90 → #92, or fold 4.1–4.2 visibility into #89).
  Reason: #90 vacuums only after a verified backup (which #91 adds) and #92 shows the failed-check state #91 adds.
- `frontend: true` for tasks 3.2 and 4.2; `frontend: false` for 1.1, 2.1, 3.1, 4.1, 4.3.
- Issues: closes/answers #89, #90, #91, #92.
