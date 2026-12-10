# Spec Delta

## ADDED Requirements

### Requirement: Schema v4 stores boards

A version 3 database SHALL upgrade to version 4 in one transaction, after the existing pre-migration copy,
by adding the `board`, `node`, and `edge` tables. The step SHALL be additive and SHALL NOT rebuild or
rewrite the existing `page`, `block`, `link`, or `setting` tables.

#### Scenario: Version 3 upgrades

- **WHEN** a version 3 database is opened by a build that supports version 4
- **THEN** the database reaches version 4 with its pages, blocks, links, and settings intact, and the board
  tables exist

#### Scenario: A failed step

- **WHEN** a statement in the version 4 step fails
- **THEN** the step rolls back, `user_version` stays at 3, and the app reports the error

#### Scenario: Fresh database

- **WHEN** the app creates a database for the first time
- **THEN** it is created at version 4 with the board tables and no pre-migration copy
