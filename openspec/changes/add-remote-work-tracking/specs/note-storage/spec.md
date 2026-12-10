# Spec Delta

## ADDED Requirements

### Requirement: Schema v6 stores the remote flag

A version 5 database SHALL upgrade to version 6 in one transaction, after the existing pre-migration copy,
by adding a `journal_day` table keyed by the date, with a binary `remote` flag whose default is not
remote. A date with no row SHALL be not remote. The `page`, `block`, `block_link`, `block_fts`, `setting`, and `board` tables SHALL stay intact.

#### Scenario: Version 5 upgrades

- **WHEN** a version 5 database is opened by a build that supports version 6
- **THEN** it reaches version 6, every date is not remote, and the existing notes are intact

#### Scenario: Version 3 and 4 go through every step

- **WHEN** a version 3 or version 4 database is opened
- **THEN** it reaches version 6 with its pages, blocks, links, settings, and board documents intact

#### Scenario: A failed step

- **WHEN** a statement in the version 6 step fails
- **THEN** the step rolls back, `user_version` stays at 5, and the app reports the error

#### Scenario: Fresh database

- **WHEN** the app creates a database for the first time
- **THEN** it is created at version 6 with the `journal_day` table present
