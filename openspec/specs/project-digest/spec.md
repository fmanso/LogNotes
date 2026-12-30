# project-digest Specification

## Purpose

Makes a named project page a consolidated, dated brief built from the journal entries that explicitly link it,
while keeping human notes and the daily record intact.

## Requirements

### Requirement: Project context comes from explicit journal references
For a named project page, context SHALL include each journal block that explicitly links the project, the
block's descendants, and its ancestor framing, narrowed by the shared source-exclusion predicates: generated
roots (`[ai]`, `[agent]`) and AI-owned sections (`## Agent digest (auto-generated)`,
`## Decisions (auto-generated)`, `## Learnings (auto-generated)`) SHALL be excluded from the page's human
notes and their descendants pruned. A linking block inside a generated subtree SHALL NOT be a journal source,
and generated descendants of a human source SHALL be pruned from its children. `human_open_tasks` SHALL exclude
tasks under generated roots or sections, `[ai]` tasks included, while `agent_tasks` stays `[agent]`-owned only.
The project page itself is never a journal source and plain-text mentions are not sources in this version.

#### Scenario: A root with children
- **WHEN** a journal block says `Worked on [[Project Alpha]]` and has child blocks with details
- **THEN** the context contains the root and all of its descendants

#### Scenario: A nested root
- **WHEN** the linking block sits under a parent block
- **THEN** the context contains the linking block, its descendants, and its ancestors as framing

#### Scenario: The project page
- **WHEN** the project page's own notes or digest mention the project name
- **THEN** they are not returned as journal sources

#### Scenario: Agent tasks
- **WHEN** today's journal contains an `[agent] … tasks` root that links the project
- **THEN** that subtree is excluded from the source set

#### Scenario: Plain mention
- **WHEN** a journal block names the project only as plain text
- **THEN** it is not a source in this version

#### Scenario: Generated content excluded from human notes
- **WHEN** the project page or journal has `[ai]`, `[agent]`, Decisions or Learnings generated content with descendants
- **THEN** human notes, sources, children and human open tasks exclude it, while agent tasks stay unchanged

#### Scenario: Linking block inside a generated subtree
- **WHEN** a journal block that links the project sits inside a generated root or section
- **THEN** it is not a journal source and its children are not returned

#### Scenario: Human open tasks exclude generated tasks
- **WHEN** an `[ai]` or `[agent]` task links the project
- **THEN** it never appears in human open tasks, and only `[agent]` tasks appear in agent tasks

### Requirement: A project page has one agent-owned digest section
A named project page SHALL hold at most one top-level `## Agent digest (auto-generated)` section. A
consolidation SHALL write only that section's subtree and SHALL leave every block outside it untouched. If the
section is absent, it SHALL be created; if more than one exists, the write SHALL be refused.

#### Scenario: First consolidation
- **WHEN** a project page has no digest section
- **THEN** the section is created and human notes remain as they were

#### Scenario: Later consolidation
- **WHEN** the digest section already exists
- **THEN** only its subtree is replaced and blocks outside it keep their text, order, and nesting

#### Scenario: Ambiguous section
- **WHEN** the page has two digest sections
- **THEN** the write is refused and the page is unchanged

#### Scenario: Self-link
- **WHEN** a proposed digest links the page it lives on
- **THEN** the write is refused or the self-link is removed before writing

### Requirement: The digest separates a living brief from a timeline
The digest SHALL contain current state, decisions, open questions, a visible last-consolidated date, and a
timeline with at most one entry per journal day. Re-consolidating SHALL replace the brief, SHALL preserve
existing timeline entries, and SHALL NOT add a second entry for a day that already has one.

#### Scenario: A new day
- **WHEN** a new journal day contributes to an existing digest
- **THEN** its timeline entry is added and the brief is updated

#### Scenario: Re-running the same day
- **WHEN** the same consolidation is applied again
- **THEN** the timeline still has one entry for that day and the page has no duplicate blocks

#### Scenario: Existing history
- **WHEN** the brief is replaced
- **THEN** timeline entries that were already present remain

### Requirement: Consolidated claims carry source days
Every consolidated claim SHALL cite the journal day that supports it, and any statement with no source SHALL
be marked as unsourced. A timeline entry SHALL link its journal day.

#### Scenario: A decision
- **WHEN** the digest records a decision found on 2026-11-20
- **THEN** the decision text includes `[[2026-11-20]]`

#### Scenario: An unsourced statement
- **WHEN** the agent cannot attribute a statement to a journal day
- **THEN** the statement is labelled as unsourced or omitted

#### Scenario: A timeline entry
- **WHEN** a day is added to the timeline
- **THEN** its entry links that journal day

### Requirement: Consolidation is validated and reports its result
A consolidation SHALL accept a brief, timeline entries, a through date, tasks to create, and task status
changes. It SHALL reject a missing or future through date, an undated timeline entry, a journal day or a
board as the target, or a task without a source day. It SHALL return the source days used and the counts it
created or closed, and SHALL update the last-consolidated date only on success.

#### Scenario: Successful result
- **WHEN** a valid consolidation is applied
- **THEN** the result names the through date, the source days used, and how many tasks were created or closed

#### Scenario: Invalid target
- **WHEN** the target is a journal day or does not exist
- **THEN** the write is refused and no notes change

#### Scenario: A board cannot be a project
- **WHEN** the target page has a board row
- **THEN** context and consolidation are refused as "a project cannot be a board" and no notes change

#### Scenario: Invalid date
- **WHEN** the through date is missing, malformed, or in the future
- **THEN** the write is refused and no notes change

#### Scenario: Failure
- **WHEN** a write fails partway
- **THEN** the previous last-consolidated date and digest remain

### Requirement: Empty brief keeps the living brief unless explicitly cleared
An empty brief SHALL keep the existing brief byte-for-byte with the same blocks and ids while timeline,
task and close changes still apply and the marker advances. Only an explicit clear flag removes the brief
sections, keeping marker and timeline in the same undo step. An empty effective reply SHALL apply nothing and
SHALL NOT advance the marker.

#### Scenario: Timeline-only keeps the brief
- **WHEN** a timeline-only consolidation is applied
- **THEN** the existing brief blocks and ids are unchanged and the timeline and marker update

#### Scenario: Tasks-only and close-only keep the brief
- **WHEN** a tasks-only or close-only consolidation is applied
- **THEN** the existing brief blocks and ids are unchanged

#### Scenario: Explicit clear removes the brief in one undo
- **WHEN** the explicit clear flag is applied to a page with a brief
- **THEN** the brief sections are removed, marker and timeline stay, and one undo restores the brief

#### Scenario: Empty reply applies nothing
- **WHEN** a consolidation request has no brief, timeline, tasks or task updates
- **THEN** nothing is written and the last-consolidated date does not move

### Requirement: Consolidation refuses stale bases and backwards dates
A consolidation SHALL refuse a `through` date earlier than the current last-consolidated date for every caller.
An optional expected base carrying both the last-consolidated date and the digest subtree hash SHALL be checked
when present; absent or null means no check, and a present but partial or malformed base is refused as malformed.
A prepared pending sheet SHALL capture that base and the exact chunk hash and refuse accept or advance-only when
either no longer matches, while sources on days after `through` do not stale it.

#### Scenario: Backwards through is refused
- **WHEN** a caller applies or advances a `through` earlier than the current last-consolidated date
- **THEN** the write is refused and nothing changes

#### Scenario: Expected base mismatch is refused
- **WHEN** a supplied expected base does not match the current marker or digest hash
- **THEN** the write is refused and nothing changes

#### Scenario: Pending sheet chunk hash goes stale
- **WHEN** a source on a sent day or a human note changes after a pending sheet was prepared
- **THEN** the sheet is stale and cannot be accepted

#### Scenario: Sources after through do not stale
- **WHEN** a source is added on a day after the sheet's through date
- **THEN** the sheet is still current and that source waits for the next refresh

### Requirement: Advance-only moves just the marker
The explicit advance-only path SHALL move only the last-consolidated marker in one undo step: creating the
digest section with only the marker when none exists, inserting a missing marker, refusing duplicate digest
sections or duplicate markers, and refusing a target at or before the current marker.

#### Scenario: Advance-only creates the digest section
- **WHEN** an advance-only confirmation runs on a page with no digest section
- **THEN** the section and marker are created and one undo removes the section

#### Scenario: Advance-only inserts a missing marker
- **WHEN** the digest section exists without a marker
- **THEN** the marker is inserted in one undo step

#### Scenario: Advance-only refuses duplicates
- **WHEN** the page has duplicate digest sections or duplicate marker lines
- **THEN** advance-only refuses and writes nothing

#### Scenario: Advance-only refuses a non-advancing target
- **WHEN** the target is at or before the current last-consolidated date
- **THEN** advance-only refuses and writes nothing

### Requirement: In-app refresh budgets whole days
The in-app refresh SHALL count fixed context (page notes, current digest, open task lists) and complete source
days oldest-first against `budget_kib`, deferring later days on whole-day boundaries and advancing `through`
only over fully sent days. Fixed context over budget, one day over budget and full re-synthesis over budget
SHALL refuse before sending with zero provider calls and no partial send.

#### Scenario: Whole days defer oldest
- **WHEN** the full source set does not fit the budget but the oldest complete day does
- **THEN** later days are deferred and reported as truncated input and through stays on the last sent day

#### Scenario: Fixed context over budget refuses
- **WHEN** page notes, current digest and tasks alone exceed the budget
- **THEN** the run refuses with the composition sentence and sends nothing

#### Scenario: Single day over budget refuses
- **WHEN** one source day plus fixed context exceeds the budget
- **THEN** the run refuses naming that day and sends nothing

#### Scenario: Full re-synthesis over budget refuses
- **WHEN** full re-synthesis does not fit the budget
- **THEN** it refuses with the full sentence and neither sends nor advances last-consolidated

### Requirement: Reply citations are validated by the app
The app SHALL validate every cited source id against the ids actually sent, derive timeline dates from one cited
day and task source days from the most recent cited day, map close-task ids only from agent tasks, and choose
`through` itself. Items that fail validation SHALL be dropped and counted; output caps count in `capped_output`.

#### Scenario: Timeline entries must cite one day
- **WHEN** a timeline reply item cites source blocks from several days
- **THEN** it is dropped and counted in dropped

#### Scenario: Tasks derive the newest cited day
- **WHEN** a task cites source blocks from several days
- **THEN** its source day is the most recent cited day and all cited days render on the sheet

#### Scenario: Close tasks name agent task ids
- **WHEN** close_tasks names an agent task id, an already-done task or an unknown id
- **THEN** only the open agent task is closed, the done task changes nothing, and the unknown id is dropped and counted

### Requirement: Opt-in projects are page ids
Scheduled refresh opt-in SHALL store page ids, not names, reconcile missing pages on load by dropping and
reporting them, and keep one global cadence across opted-in projects.

#### Scenario: Opt-in survives rename
- **WHEN** an opted-in project page is renamed
- **THEN** the stored page id remains opted in

#### Scenario: Missing opt-in is dropped
- **WHEN** an opted-in page id no longer exists
- **THEN** load drops it and reports the count until dismissed

### Requirement: Nothing new is not invented work
When no journal source has appeared since the last consolidation, the operation SHALL be able to report that
there is nothing new and SHALL NOT invent activity, change the brief, or add timeline entries.

#### Scenario: No new sources
- **WHEN** the latest source day is not later than the last-consolidated date
- **THEN** the result can say there is nothing new and the digest stays unchanged

#### Scenario: Full re-synthesis
- **WHEN** the caller explicitly asks for a full re-synthesis
- **THEN** all explicit journal sources are read again and the brief is rebuilt

### Requirement: Human notes are context, never a write target
The project page's blocks outside the digest SHALL be available to the agent as context and SHALL remain
untouched by the consolidation write.

#### Scenario: Human notes inform the brief
- **WHEN** the human notes contain a project constraint
- **THEN** the agent can use it in the brief

#### Scenario: Human notes survive
- **WHEN** a consolidation replaces the digest
- **THEN** the human notes outside the section are byte-for-byte unchanged
