# Spec Delta

## ADDED Requirements

### Requirement: Remote days travel in the Markdown

Export SHALL write `remote-work:: true` as the first line of a remote journal day's file, before its
bullets. Import SHALL read that line before the block parser runs; a file without it SHALL import as not
remote. The flag SHALL be applied in the same transaction and undo step as the day's blocks.

#### Scenario: Export a remote day

- **WHEN** a journal day is marked remote and the graph is exported
- **THEN** `journals/YYYY_MM_DD.md` starts with `remote-work:: true` and keeps its bullets

#### Scenario: Export a non-remote day

- **WHEN** a journal day is not remote
- **THEN** its file carries no `remote-work` line

#### Scenario: Import a remote day

- **WHEN** a journal file starts with `remote-work:: true`
- **THEN** the day imports as remote with its blocks

#### Scenario: An absent property is not remote

- **WHEN** a journal file has no `remote-work` line
- **THEN** the day imports as not remote

#### Scenario: One undo

- **WHEN** an import changes the remote flags and the user presses undo once
- **THEN** the previous flags and the previous blocks return together
