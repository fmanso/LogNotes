# Tasks

## 1. Schema v6

- [x] 1.1 Add `SCHEMA_V6` creating `journal_day(date, remote)` with the binary check, bump `SCHEMA_VERSION` to 6, and add a `v5.sql` fixture. Verify `cargo test -p lognotes-core --test migrations`.
- [x] 1.2 Add migration tests for a v5 database, a v4 database through every step, a failed v6 step that keeps `user_version` at 5, and a fresh database at v6. Verify the migration test names the flag and the new table.
- [x] 1.3 Update the schema section of `lognotes-core/SPEC.md` with v6 and `journal_day`, and verify the document matches the SQL.

## 2. Core model and queries

- [x] 2.1 Add `Store::remote_on(date)` and `Store::set_remote(date, remote)`; validate the date and upsert `journal_day` without creating a page row. Verify a mark on an unwritten day stores no page and no block.
- [x] 2.2 Carry the flag on `JournalDay` and the day's `PageView`; verify a written day and a day page read the same value.
- [x] 2.3 Add calendar-quarter math, `RemoteQuarter`, and `Store::remote_quarters()`, counting only journal days with a non-whitespace block and formatting the percentage with two decimals. Verify quarter boundaries, `2/3 -> 66.67`, unmarked days as not remote, whitespace-only blocks excluded, and an empty quarter with no percentage.
- [x] 2.4 Add `Action::SetRemote` for import only, returning the previous flag, and verify one import undo restores the flags and blocks together.

## 3. Markdown portability

- [x] 3.1 Export `remote-work:: true` as the first line of a remote journal file, add `ParsedPage.remote`, and read the property before the block parser; apply it through `Action::SetRemote` in the same transaction. Verify a remote day round-trips, an absent property imports as not remote, and one undo restores the previous flag.
- [x] 3.2 Update the export/import section of `lognotes-core/SPEC.md` with the day property, and verify the document matches the code.

## 4. Journal bridge

- [x] 4.1 Add `Command::SetRemote` and a `set_remote(date, remote)` invokable that writes outside app undo and answers with a fresh snapshot. Verify `Ctrl+Z` leaves the flag set and the QML invokable scan passes.
- [x] 4.2 Add a `remote` role to the journal model, set it on day headings and day page headers, and verify both rows report the stored value.
- [x] 4.3 Compute the current quarter and the history in the snapshot, expose `remote_current`, `remote_history`, and `page_remote`, and verify the JSON labels, counts, two-decimal percentages, newest-first order, and the zero-data current quarter.

## 5. QML

- [x] 5.1 Add the compact `Remote` control to the journal heading and the day page header, and verify the state follows the store in both places.
- [x] 5.2 Add the journal strip with the current quarter and the `REMOTE WORK` section in Settings, and verify both update after a mark.
- [x] 5.3 Add `Ctrl+Shift+R` for the day of the focused block and for a day page, and verify it does nothing on a board.
- [x] 5.4 Update `lognotes-qt/SPEC.md`, `architecture.md`, `README.md`, and `goal-and-requirements.md` with the flag and the quarterly percentage, and verify the documents match the behavior.

## 6. Verification

- [x] 6.1 Extend `lognotes-qt/src/livetest.rs` with the remote-work scenario: mark today, check the strip and Settings, export and import, mark an empty day, check the two-decimal percentage, and screenshot the journal and Settings. Verify `make livetest` passes.
- [x] 6.2 Confirm the current main-spec coverage still passes with `python3 scripts/spec-coverage.py` and `make lint`; the new scenarios are cited or baselined when the change is archived.
- [x] 6.3 Run `make test`, `make lint`, `make livetest`, and `openspec validate add-remote-work-tracking --strict`; verify all four pass.

## Workflow follow-up

- Archive the change after the review requirements are satisfied.
- After archiving, add `// Scenario:` citations for the `remote-work`, `note-storage`, and
  `markdown-portability` scenarios or baseline the UI-only ones, then run `make lint`.
- Verify the archived `remote-work` spec against the main specs.
