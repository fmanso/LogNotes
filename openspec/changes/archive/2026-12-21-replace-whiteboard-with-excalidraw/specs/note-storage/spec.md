# Spec Delta

## ADDED Requirements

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
