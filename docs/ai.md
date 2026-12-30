# Dump and sort with a model

`/dump` turns one block into a tree of blocks. LogNotes sends the block to a chat-completions endpoint you name, shows the proposed tree in a sheet, and writes only the lines you keep. Accept writes the tree as ordinary blocks in one undo step, so `Ctrl+Z` puts the original block back.

There is no bundled model and no account. Until you write `lognotes-ai.json`, `/dump` tells you where the file belongs and writes nothing.

## The settings file

LogNotes reads the settings from a JSON file beside the database:

- Linux: `$XDG_DATA_HOME/lognotes/lognotes-ai.json`, or `~/.local/share/lognotes/lognotes-ai.json` when `XDG_DATA_HOME` is unset.
- Windows: `%LOCALAPPDATA%\LogNotes\lognotes-ai.json`, with `%APPDATA%\LogNotes` as the fallback.

The file takes these keys. Only `base_url` and `model` are required.

| Key | Type | Meaning |
| --- | --- | --- |
| `base_url` | string | The endpoint's base, including any version prefix, such as `https://opencode.ai/inference/go/openai/v1`. |
| `endpoint` | string | The path appended to `base_url`. Defaults to `/chat/completions`. |
| `model` | string | The model name the endpoint expects. |
| `headers` | object | Extra request headers. A header value may read an environment variable with `${env:NAME}`. |
| `session` | object | `{"header": "x-opencode-session", "id": "..."}` keeps one conversation together across calls. Shared by all AI features by default; a feature can override the id with its `session_id` setting. |
| `timeout` | number | Seconds to wait for an answer. Defaults to 45. |
| `json` | object | How the endpoint is told the reply must be JSON. See provider quirks. |
| `params` | object | Extra fields merged into the request body. |
| `prompt` | string | `/dump` only: replaces the bundled instructions that tell the model the reply shape. Never replaces a feature's `prompts/<feature>.md`. |
| `max_nodes` | number | `/dump` only: the most blocks a dump proposal may keep, from 1 to 200. Defaults to 200. |
| `max_pages` | number | `/dump` only: the most page names sent with the block. Defaults to 300. |

## Use opencode-go

```json
{
  "base_url": "https://opencode.ai/inference/go/openai/v1",
  "model": "deepseek-v4.1-flash",
  "headers": {
    "Authorization": "Bearer ${env:OPENCODE_API_KEY}",
    "User-Agent": "lognotes/0.1.0"
  },
  "session": {
    "header": "x-opencode-session",
    "id": "lognotes-desktop"
  }
}
```

LogNotes expands `${env:OPENCODE_API_KEY}` when it loads the file, so the key stays in your environment instead of the file. A missing variable is an error that names the variable.

`User-Agent` is optional. When the file does not set one, LogNotes sends `lognotes/<version>`.

## Use a local Ollama

```json
{
  "base_url": "http://127.0.0.1:11434/v1",
  "model": "llama3.2",
  "json": {
    "field": "format",
    "value": "json",
    "retry_without": false
  },
  "timeout": 120
}
```

Ollama asks for JSON through `format: "json"`. Its OpenAI-compatible endpoint accepts the same request shape.

## Provider quirks

The default `json` block sends `response_format: {"type": "json_object"}`. If the endpoint answers 400 or 422, LogNotes retries once without that field, because several providers reject a field they do not know. Set `"retry_without": false` to turn the retry off.

Set `"field": null` to send no JSON marker at all:

```json
"json": { "field": null, "retry_without": false }
```

`params` merges extra fields into every request body. `model` and `messages` are written after `params`, so they win:

```json
"params": { "temperature": 0.2, "top_p": 0.9 }
```

`prompt` replaces the bundled instructions. Keep the reply shape the sheet expects, a JSON object or array with `text`, `marker`, `scheduled`, and `children`.

## What leaves the machine

LogNotes sends the model instructions and three pieces of your data:

- The focused block's text, after the `/dump` token is removed.
- Today's date, so the model can resolve "tomorrow" and "next Friday".
- Up to `max_pages` page names, so the model can link a block to a page that already exists.

The request goes only to `base_url`. The rest of the database, the other blocks, the file paths, and the app's settings stay local. There is no telemetry.

LogNotes checks the block before sending. An empty block is refused with "the block is empty; write something to sort first", and a block over 8 KiB is refused with its size. Both sentences appear in the sheet and nothing is sent.

## What you will see when it fails

Each failure keeps the source block where it was and puts a sentence in the sheet:

- No settings file: `no AI settings at <path>; it needs "base_url" and "model"`.
- Refused credentials: `the model refused the credentials (401): <message>`.
- Timeout: `the model did not answer within 45 seconds`, or whatever `timeout` says.
- An unreachable endpoint: `could not reach the model: <detail>`.
- A malformed reply: `the model replied with something unreadable: <detail>`. The reply itself sits under the message with a Copy button, so you can see what the model sent.
- Any other status: `the model returned <status>: <message>`.

Close the sheet, fix the file, and run `/dump` again. The block keeps its text, with the `/dump` token removed, until you press Accept.

## The AI foundation and Settings sub-view

Settings has one **AI** row between **DATA** and **REMOTE WORK**. It opens a dedicated AI sub-view
(`SettingsPage.qml`, rendered from the bridge's single `ai_state` JSON): **PROVIDER**, **GENERAL**,
**WAITING FOR REVIEW** (only when a prepared result is waiting) and **FEATURES**. QML never reads
`lognotes-ai.json`, never hard-codes the eleven features or their settings, and never shows a header,
key or base-URL path. **Back to Settings** (or Esc) returns to Settings with focus on the **AI features**
row.

The provider section reads only from `lognotes-ai.json`:

- No file: `No provider configured`, the expected path beside the database, and **Open folder**. Every
  feature stays inert and silent: nothing is sent until a provider file exists and a feature runs.
- File present but invalid: the `ConfigError` sentence verbatim.
- File valid: the endpoint host and model, never headers; **Test connection** sends a tiny JSON-shaped
  prompt (`Reply with {"ok":true}`) through the same `ai::complete` path, including the configured JSON
  field. It adds a small token cap only when `params` set none, treats any 2xx response carrying
  assistant content as success, reports latency, and otherwise shows the actual `FetchError` sentence.
  It never sends note content.

### Settings keys

All AI settings live in the existing `setting` table as TEXT:

- `ai.enabled` — master switch, default on (inert without a provider file). When off, every AI
  entry point is hidden or inert: the `/dump` slash command disappears, `dump_block` refuses before
  the provider request, Test connection sends nothing, and no pending payload can be sent.
- `ai.language` — `auto` (default), `es`, `en`. One language instruction line is appended to every
  feature's system prompt.
- `ai.confirm_before_send` — default on. Manual runs of new features show a pre-send line with
  Send/Cancel; `/dump` is exempt in v1 and keeps its one-step sheet. Scheduled runs never ask: enabling
  the schedule is the consent.
- `ai.feature.<id>.enabled` — default off, except `dump` which defaults on.
- `ai.feature.<id>.model` — empty means the file's `model`; a non-empty override clones `Config` and
  replaces `model` only.
- `ai.feature.<id>.session_id` — empty means the shared config session. A non-empty value replaces the
  id while keeping the configured header name. When `lognotes-ai.json` has no `session` block there is
  no header name to keep, so the setting is **inert**: no session header is sent, no header name is
  invented, and the Settings row renders a static caption instead of an input.
- `ai.feature.<id>.schedule.mode` / `.schedule.day` / `.schedule.time` — shared schedule keys for
  schedulable features (`day` is weekly-only). History (`last_attempt` / `last_success`) is derived from
  `ai_run_log` and is never stored as a setting.
- `ai.feature.<id>.<param>` — any control declared in that feature's registry settings schema.

Unknown or malformed stored values fall back to the declared default on read; a malformed write is
refused and never replaces the stored value. The Settings renderer is schema-driven: `bool` (switch),
`text` (`QuietField`), `number` (bounded stepper), `enum` (segmented `QuietButton`s), `schedule`
(mode, weekly day, 24h time and summary) and `list` (fields with Add/Remove). No feature hand-codes its
settings QML.

### Canonical feature ids and badge sources

The registry fixes the eleven ids, their titles, blurbs, prompt slots (`lognotes-core/prompts/<id>.md`)
and one declared `badge_source` each:

| id | title | badge_source |
| --- | --- | --- |
| `dump` | Dump and sort | `none` |
| `day_close` | Day close | `pending_run` |
| `weekly_review` | Weekly review | `pending_run` |
| `project_digest` | Project digest | `pending_run` |
| `ask_journal` | Ask the journal | `none` |
| `catch_up` | Catch-up brief | `none` |
| `curation` | Curation inbox | `proposals` |
| `decisions` | Decision extraction | `pending_run` |
| `open_threads` | Open threads | `proposals` |
| `meeting_minutes` | Meeting minutes | `none` |
| `learnings` | Reusable learnings | `pending_run` |

Badge counts are derived, never stored: the count of unexpired `ai_pending_run` rows for a
`pending_run` feature, or unexpired `ai_proposal` rows for a `proposals` feature, or zero for `none`.
A feature never sums two sources and the two units are never mixed. Expired rows never count, even
before the sweep. `ai_dedup` and `ai_run_log` rows never count.

## Provenance: source exclusion and task ownership

Two predicates are kept apart and never merged.

**Source exclusion** (`project::is_generated_root` / `is_generated_section`) excludes generated content
from every feature's sources: project context, search/retrieval, curation and its prefilters, and any
other scope a feature assembles.

- A **generated root** is a **top-level** block (`parent_id` null) whose text, after `trim_start`,
  starts with `[ai]` followed by end-of-text or whitespace, **or** the legacy `[agent]` prefix rule
  (`project::is_agent_root`). `[ai]` is case-sensitive with a word boundary: `[AI] …`, `[ai]foo`,
  nested `[ai] …` and mid-text occurrences are human content. The root's whole descendant subtree is
  generated, whatever its text says. Multiple `[ai]` roots on one page are allowed.
- A **generated section** is a **top-level** block whose text, trimmed at both ends, is exactly one of
  `## Agent digest (auto-generated)`, `## Decisions (auto-generated)` or
  `## Learnings (auto-generated)`. The section is the heading block plus its descendant subtree only;
  the next top-level sibling is human content. Extra text, different casing and nested headings are
  human blocks.
- Each AI-owned heading is unique per page. If a page has two or more top-level blocks with the same
  AI-owned heading, an operation that would write or replace that section, or read it as the feature's
  previous output, is refused before any provider call with a sentence naming the page and heading; it
  leaves a `refused` run-log row (`billed = false`) and changes no notes. Both duplicate sections stay
  excluded from sources, and human blocks around them stay byte-identical.

**Reserved prefix:** source exclusion is textual. A human **top-level** block that literally starts
with `[ai] ` (or `[ai]` followed by whitespace) is treated as generated and excluded from sources,
subtree included; there is no way to tell it from a generated root by text alone. Indent it or prefix
other text to keep a human note in sources. A human block added as a child under a generated heading is
inside the generated section: it is excluded from sources, and a feature refreshing that section may
replace it. Exclusion alone never deletes or rewrites a block.

**Project context scope (#104):** `Store::project_context` honours both predicates for every caller.
`human_notes` is the page outside generated roots/sections; a linking block inside a generated subtree is
not a journal source; generated descendants of a human source are pruned from its children; and
`human_open_tasks` excludes generated roots/sections, `[ai]` tasks included. `agent_tasks` stays
`[agent]`-owned only. The MCP tool names and JSON shape do not change, but external agents receive this
strictly narrower scope: generated content is no longer fed back as human notes.

**Task ownership** is separate: `project::is_agent_root` still matches only `[agent]`, so `[agent]`
tasks belong to the external MCP agent and `[ai]` tasks belong to in-app features. `closable_agent_tasks`
keeps refusing `[ai]` tasks; MCP can never close an in-app task and vice versa. Human blocks are never
rewritten, except the three exceptions declared by their own issues: curation inbox (#107), open
threads (#109) and meeting minutes with `keep_source` off (#110).

## Shared validation counters

Every feature's parse/validate returns one shape:
`{ items, sentence, dropped, capped_output, truncated_input: { blocks, days }, raw_reply }`.
Counting order is **entry cap → validation → output caps**; no item is counted twice and there is no
bare `truncated` counter.

- `dropped` — items removed by validation or by the feature's hard entry cap on the raw reply. Unit:
  items.
- `capped_output` — otherwise-valid output items trimmed by output caps after validation. Unit: items.
- `truncated_input.blocks` — **citable source blocks** not sent because the input budget or a declared
  input cap cut them. `truncated_input.days` — distinct source days with at least one omitted citable
  block (0 for a scope with no journal days). Never added to item counts.
- Context trimming (existing titles, page names and the like) is **not** a counter and is never
  recorded in the run log; it appears only in the sheet sentence in its own unit (for example
  `12 page names omitted`).

Source-id discipline: blocks are sent with short ids (`b1`, `b2`, …) plus day/page framing, and claims
carry `citations: [...]`. A claim citing an id that was not sent is dropped; citations render as
`[[YYYY-MM-DD]]` day links. A claim with no surviving source is dropped or labelled unsourced by the
feature, never silently kept.

## Shared persistence

The schema migration v10 adds four tables. Pending payloads are the only place note text is duplicated
at rest; everything else holds hashes and metadata.

- `ai_pending_run` — `{ feature, period, subject_id, payload, created_at, expires_at }`, linked to the
  run-log row that produced it. Default expiry 7 days (a feature may declare shorter). Expired rows are
  deleted on launch/timer and the linked unaccepted `success` row transitions to `expired`, without
  payload.
- `ai_proposal` — pending proposals only: `{ feature, payload, fingerprint, created_at, expires_at }`.
  Default expiry 30 days. Deciding a proposal (accept, reject, or judge leave-as-is) deletes its row
  and payload immediately and writes an `ai_dedup` record.
- `ai_dedup` — one hash-only record per decided item, unique per `(feature, fingerprint)`:
  `{ feature, state (accepted|rejected|judged_leave), fingerprint, source_hash, title_hash,
  target_page_id?, created_at }`. Normalised titles are stored only as hashes, never in clear. There is
  no payload and no `expires_at`: `ai_dedup` never expires and sits outside badge counts and every
  purge (master-off and feature-off keep it).
- `ai_run_log` — one row per run, billed or not: `{ feature, period, schedule_period, subject_id,
  started_at, outcome (success|failure|empty|refused|expired|purged), billed, complete, sentence,
  dropped, capped_output, truncated_input_blocks, truncated_input_days, source_hash, output_hash,
  accepted_at }`. Metadata only, never payload or note text. No row is written only for no provider
  configured and confirm-before-send cancelled; every other run records one row.
  - `billed = true` exactly when the run invoked `ai::complete` (the internal JSON-mode retry is part
    of the same attempt). `refused` (pre-send rejection: over budget, duplicate AI-owned heading,
    invalid scope) is `billed = false`, moves backoff, does not satisfy the period/slot and does not
    count toward the cap. Local `empty`/`success` results are `billed = false`, satisfy the period/slot
    and do not count toward the cap.
  - `period` is semantic: `day_close` → date being closed (`YYYY-MM-DD`, including a manual run for day
    D), `weekly_review` → `YYYY-Www`, `project_digest` → through date `YYYY-MM-DD` with `subject_id`
    the project page id, `curation` → `YYYY-Www` with `subject_id` null. Other features declare theirs
    in their own issue; a feature with no natural period uses the run date. `schedule_period` is the
    schedule slot (`YYYY-MM-DD` daily, `YYYY-Www` weekly) beside it, scoped per `subject_id`; a manual
    run of a schedulable feature records its slot, and unscheduled features record null.
  - Acceptance is recorded in place on the run's own row: `accepted_at`, post-edit `output_hash`, and
    `complete = true` only when everything proposed was accepted with `dropped = 0`,
    `capped_output = 0` and no feature completeness condition failed. Partial acceptance records
    `complete = false` and keeps `source_hash`; `source_hash` is never cleared to mark partial work.
    Accepting with zero items is a rejection (payload deleted, `accepted_at`/`complete` stay null).
    Rejecting a pending run leaves `accepted_at`/`complete` null and satisfies its period and slot.
    Accepting a run never mutates a prior accepted row; freshness reads the latest accepted row for
    `(feature, period, subject_id)`. An accepted output stands in for its source only with
    `complete = true` plus a matching `source_hash`.
  - `expired` and `purged` are transitions of an unaccepted `success` row when its pending run expires
    or is purged; an accepted row never transitions and its hashes are never rewritten.
  - History derives `last_attempt` from every run row and `last_success` from `success`/`empty` rows
    (including former successes later transitioned to `expired`/`purged`), scoped per feature and
    `subject_id` (null is the feature-level bucket).

Turning the master switch off purges all unaccepted pending runs and proposals (payloads included) and
transitions linked unaccepted `success` rows to `purged`; turning one feature off purges only that
feature. Pending proposal expiry/purge deletes the proposal and leaves producing run outcomes at
`success`. Purge warnings/modals appear only for features whose declared `badge_source != none` and with
unaccepted pending work; `badge_source = none` features (`dump`, `ask_journal`, `catch_up`,
`meeting_minutes`) show no purge warning and no modal.

## Scheduling and validation policy

There is no daemon. A schedulable feature is due when the app runs (launch and coarse timer), its latest
schedule slot is not consumed, no live pending result for that slot waits, backoff has elapsed and the
billed-attempt cap for the slot is not reached. A missed run fires once for the latest missed or current
period, never as a backlog. Due calculation is a pure function of injected local/UTC now plus the
run-log rows.

- A `success` consumes the slot (including one that defers scope); an `empty` consumes it only for the
  `source_hash` recorded on its row, so changed material reopens the slot. `refused`/`failure` do not
  consume it.
- A `failure` or `refused` row backs off exponentially from `last_attempt`: 15 minutes doubling to a
  6-hour cap. A success or empty resets backoff.
- At most 5 billed attempts per `(feature, schedule_period, subject_id)`; only `billed = true` rows
  count. Manual billed runs count toward the cap but are never blocked by it.
- An unreviewed success whose pending result expired or was purged does not satisfy its period/slot and
  does not block a re-run.
- Scheduled results write a pending sheet that never auto-opens; the app-level strip/row and Settings'
  **WAITING FOR REVIEW** list it, and clicking opens the shared review frame.

## Shared review sheet and composite undo

`AiReviewDialog.qml` is the shared frame: title, sentence, confirm/busy/error states, raw reply with
Copy, fixed-order validation counters, generation guard, focus handling, keyboard operation and
accessible names. Bodies plug into the frame:

- `TreeLineBody.qml` — flat `{ index, depth, text, marker, scheduled, badge, citations, note }` lines
  with checkboxes, parent-uncheck cascading, muted badge chips and `[[YYYY-MM-DD]]` citation lines. The
  optional `note` is muted second-line text before the citations and is part of the row's accessible name
  (#104). Used only by `/dump` and day close/weekly review/project digest (#102/#103/#104).
- Feature-owned bodies for #105–#111 (answer, brief, inbox, triage, minutes, decisions, learnings) live
  in the same frame; the tree-line schema deliberately grows no editable fields, pickers or disabled
  rows. `FixtureBody.qml` is the #101 test/livetest fixture.

`/dump` is the first caller and keeps its one-step sheet, **Sorting…** busy state, line object names and
behaviour, and is exempt from confirm-before-send in v1.

The shared **composite undo** primitive (`Store::apply_composite`) writes page creation, block inserts,
deletes, content updates (`Action::SetContent` under `Action::Composite`) and marker/schedule changes in
one transaction and one undo group. One undo restores prior content byte-identical and removes/reverts
the whole group; redo reapplies it. It covers note content only: undoing an accepted proposal does not
restore inbox/proposal rows, remove `ai_dedup` records or clear the run log's `accepted_at`.

## Day close and standup draft

**Day close** turns one journal day into a short record and a standup draft. It is off by default and
opens from **Close the day** on a journal day heading or a day page header, from `/close` in any block
of that day, or from a daily schedule.

### What is sent

The scope is D's human blocks read through `page_blocks_all` on D's journal page (folded descendants
included), excluding generated roots and sections (`[ai]`, `[agent]` and the three AI-owned headings)
so a previous `[ai] Day close` is never a source. D's blocks are followed by the **explicit extra
sources** from `Store::agenda_sources(D, 0)`: open scheduled tasks due on D or overdue as of D, with
generated-subtree rows excluded by the same predicates and rows already among D's blocks deduped by
block id. The confirm line counts what is actually sent: blocks, agenda rows and the oldest agenda due
date.

Each source is numbered (`b1`, `b2`, …) and citable. A citation renders its home page: a journal day
row as `[[YYYY-MM-DD]]`, a named-page row as `[[Page name]]`; the scheduled date is never a citation
target. The source hash used by the run log is a versioned, length-prefixed serialisation of the exact
sent scope (day blocks in tree order, then agenda rows in agenda order) with kind, block id, parent id,
depth, marker, scheduled date, home page and content. Editing a block of D or a sent agenda row (or
completing or rescheduling it) changes the hash.

The input budget is `ai.feature.day_close.budget_kib`, default 24 KiB (4–128, step 4). It counts all
variable source text sent, blocks plus agenda rows, not the bundled prompt. Over budget stops before
sending — zero provider calls, no truncation, no partial close — with an `ai_run_log` row outcome
`refused` and `billed = false` (backoff moves; period, slot and the 5-billed-attempt cap are untouched).
`truncated_input` is always `{blocks: 0, days: 0}` for this feature.

An empty scope (no blocks and no agenda sources after exclusion and dedupe) resolves locally: zero
provider calls, nothing written, an `empty` row with `billed = false` and the empty scope's
`source_hash`, satisfying period and slot D for that chunk hash until material is added. A non-empty
scope whose validated reply has no citable lines is `empty` with `billed = true`.

### Reply, review and writing

The reply is validated JSON:

```json
{"moved":[{"text":"…","citations":["b1"]}],
 "blocked":[…],"decisions":[…],"tomorrow":[…]}
```

An item with no citation or citing an id that was not sent is dropped and counted in `dropped`; items
over `ai.feature.day_close.max_items` (default 5) per section are counted in `capped_output`. The code
validates only those rules; "`tomorrow` restates open tasks" and "`decisions` only states explicit
decisions" are prompt and review discipline. `decisions` never writes to `## Decisions (auto-generated)`.

The review sheet is the shared `AiReviewDialog` frame with `TreeLineBody` lines in fixed section order
`Moved`, `Blocked`, `Decisions`, `Tomorrow`; every line is plain text with no marker or scheduled date
and shows one link per distinct destination. Unchecking a line shows the partial-close notice. On
accept, D gets one `[ai] Day close` root at the end of the day, with section headings and cited plain
lines (`tomorrow` is never a task and never enters the agenda). Accepting replaces an existing single
`[ai] Day close` root in one composite undo step (delete + insert). More than one existing
`[ai] Day close` root on D refuses before any provider call, writes nothing, and logs a `refused` row.
If the existing close no longer hashes to the last accepted run's `output_hash` (edited by hand), or
there is no recorded hash, the sheet warns and requires a second **Replace the close** confirmation.

Accepted runs update their own `ai_run_log` row: `accepted_at`, `output_hash` (hash of the written
close subtree), and `complete` — true only when every validated line was accepted, `dropped = 0`,
`capped_output = 0`, and all four sections were on. A partial close records `source_hash` and
`output_hash` with `complete = false`; the source hash is never cleared to mark partiality. Freshness
is the latest accepted row for `(day_close, D, null)`.

### Standup copy

**Copy standup** is local (no provider call). It copies three plain lines:

```text
Yesterday: D's moved lines
Today: D's tomorrow lines plus the open agenda for D+1
Blockers: D's blocked lines
```

Lines are joined with `; `, groups with no lines print `none`, and citation links, task markers and
leading list markers are stripped. The agenda for D+1 comes from `agenda_sources(D+1, 0)` so generated
rows never appear; overdue rows carry ` (overdue YYYY-MM-DD)`. A `tomorrow` line already covering an
agenda row is not repeated: exact by cited block id when copied from the sheet, normalised text (links,
markers, case and whitespace stripped; equal or one containing the other) from a written root. The
sheet's button copies the currently checked lines without accepting anything. A `[ai] Day close` root
also shows **Copy standup** under it; it uses that root's journal day as D, even when older, and the
confirmation names both dates: `Copied standup for the morning of D+1 (day closed: D).`

### Schedule, pending runs and Settings

`ai.feature.day_close.schedule.mode` is `manual` (default) or `daily` at
`ai.feature.day_close.schedule.time` (default `18:30`). A due daily run closes the latest due period D
(not the launch day and never a backlog) and stores a prepared sheet in `ai_pending_run` behind the
shared pending strip/chooser; it never opens a dialog on launch or focus and never writes without
review. `refused` and `failure` rows back off in the same slot without consuming it; an accepted close
or a live pending result avoids a duplicate. `badge_source = pending_run`; expiry is 7 days and turning
the master switch or Day close off purges pending closes with the shared purge warning while keeping
the run log and dedup records.

Settings rows, rendered from the registry schema: `Input budget` (24 KiB), `Moved`, `Blocked`,
`Decisions`, `Tomorrow`, `Items per section` (5), `Copy standup button`, schedule (`Manual`/`Daily`,
time `18:30`) and the model override. The schedule summary reads `Runs daily at 18:30 and sends without
asking.` in daily mode and `Runs only when you start it.` in manual mode.

## Weekly review and manager update draft

**Weekly review** consolidates one ISO week into a review sheet and an optional manager/1:1 update
draft. It is off by default and opens from **Weekly review** in the AI sub-view's Weekly review row and
in the thin AI row under RemoteStrip in the journal view. Both buttons are hidden when the master
switch, the feature switch, or a valid provider file is missing. There is no slash command. The sheet
title and the pending labels use the ISO week-year (`%G-W%V`, for example `2026-W01`), never the
calendar year.

### Week selection

`ai.feature.weekly_review.week` is `current` (default) or `last_complete` and always decides a
manual run. With `confirm_before_send` on, the confirm step shows a **Week** segmented choice
pre-selected from the setting; on a Monday whose current week has no entries yet it pre-selects
`Last complete week` as a presentation-only convenience, and choosing either value re-assembles the
scope and updates the confirm line before Send. Switching to an empty week resolves locally as the
empty result (`Close` only); switching to an over-budget or duplicate-root week logs a `refused` row
and shows the hint while keeping the Week selector usable so another week can be picked. The sheet
never writes the setting. With `confirm_before_send` off the run uses the setting directly without
the Monday exception or selector.
Cancelling the confirm writes no run row and sends nothing. A scheduled run prepares the due week of
its latest schedule slot, not the launch week, and never queues a backlog.

### What is sent

The scope is the week's journal days in Monday–Sunday order (`Store::journal_pages` filtered to the
range, blocks via `page_blocks_all`), open agenda rows, known page names, and the bundled prompt
only. Generated roots and sections are excluded by the #101 predicates, with one explicit exception:
a day's complete accepted `[ai] Day close` may stand in for that day.

A day's close substitutes for the full day only when the latest accepted `ai_run_log` row for
`(day_close, D, null)` has `complete = true` **and** `DayCloseScope::assemble(store, D)` recomputed on
this run still hashes to the row's recorded `source_hash`. Partial closes (`complete = false` even
with a matching hash), days edited after their close, days whose sent agenda row was completed or
rescheduled, days with no recorded hash, and days without a single close root send their full human
blocks instead. Close lines are citable summaries; their citation resolves to the day (`[[YYYY-MM-DD]]`),
not to the original block.

The agenda is the currently open scheduled tasks read through `Store::agenda_sources(anchor, 0)`:
horizon `0`, anchor `A = min(today, week's Sunday)` — the Sunday ending a past reviewed week, or today
when today falls inside the reviewed week. It is the agenda as it stands at execution time; no
history is reconstructed. Generated-subtree rows, `[ai]` tasks included, are excluded. Rows whose
block is already sent inside a full day of the week are deduped by block id; a row from a day
substituted by its close stays an agenda source. Each row is a citable source; a journal-day row cites
as `[[YYYY-MM-DD]]`, a row on a named page cites `[[Page Name]]`, and the scheduled date is never
cited. `next_week` derives from this one agenda read.

Known page names are capped by `ai.feature.weekly_review.max_pages` (default 300). Candidates are
named, non-board pages only; journal days, boards and the fixed `Weekly review` page never consume
slots. Selection fills the cap in three deterministic tiers, ties broken by `name_key`: (1) pages
explicitly linked from the sent sources (week blocks, substituted close lines, agenda rows), most
linked first; (2) pages holding sent agenda rows; (3) the most recently updated remaining named pages.
The selected names are presented to the model sorted (sorted order never decides selection). Omitted
page names are trimmed context: they appear in the confirm/sheet sentence in their own unit (`N page
names omitted`) and never in `truncated_input.blocks`; the run-log sentence also omits the omitted
count, while the sheet (and a pending sheet's stored success sentence) keeps it.

The confirm line states the date range, days sent in full, days substituted by a close, oldest whole
days dropped with their dates, open agenda rows and anchor, page names sent/omitted, and destination
(host · model, never headers, key or path).

### Deterministic input budget

`ai.feature.weekly_review.budget_kib` defaults to 64 KiB (16–256, step 8). The budget counts all
variable content sent — full days or their closes, agenda rows and the page-name list — not the bundled
prompt. Fresh complete closes are already preferred for their days (they are shorter than full days).
If the assembled scope still exceeds the budget, whole oldest days are dropped one at a time until it
fits; no partial day is ever sent. The final scope reports `truncated_input {blocks, days}` with both
units and the dropped dates, and the sheet shows the partial-week notice. If what remains still does
not fit — a single day plus fixed context, or the fixed context (agenda + page names) alone — the run
stops before sending with zero provider calls and a sentence naming the day, its size and the fixed
share (or the fixed context alone), naming the budget setting. The stop leaves a `refused` run-log row
with `billed = false`; it moves backoff, leaves the period/slot unconsumed and counts nothing toward
the 5-billed-attempt cap. A scheduled retry waits for backoff in the same slot instead of re-assembling
the scope every tick and re-refusing; a manual retry is never blocked.

An empty week — no days/closes and no agenda rows after exclusion and dedupe — resolves locally with
zero provider calls, nothing written, and an `empty` row with `billed = false` and the empty scope's
`source_hash`, satisfying the period/slot for that chunk hash; adding material reopens the slot. A
non-empty provider reply whose validated items are all dropped/capped is `empty` with `billed = true`.

### Reply, review sheet and writing

The validated JSON reply is:

```json
{"projects":[{"name":"LogNotes","progress":[{"text":"…","citations":["b1"]}],
              "blocked":[…]},…],
 "achievements":[…],"recurring_blockers":[…],"open_commitments":[…],"next_week":[…]}
```

A project name must match a page name sent in the prompt or its items move into a single `Other`
project placed last; it is never written as fact. Every item must cite a sent source id; uncited items
and unknown ids are dropped and counted in `dropped`, and items over `max_items` (default 7) per
section are counted in `capped_output`. Section switches (`progress`, `achievements`,
`recurring_blockers`, `open_commitments`, `next_week`) omit disabled sections.

The shared `AiReviewDialog` frame shows `TreeLineBody` lines in fixed order: project headings at depth
0 badged `Project` with no citations, their `Progress` and `Blocked` children at depth 1, then
`Achievements`, `Recurring blockers`, `Open commitments` and `Next week` at depth 0. Empty sections and
projects with no kept items have no heading line. All lines start checked; project headings cascade
their children. The footer counts selected/total lines including project headings, and offers the
optional **Draft update** action.

On accept, the accepted selection is written to the fixed page **`Weekly review`** as one week root
`[ai] Weekly review · YYYY-Www`, replacing any previous root for that week. Project headings are
`[[Project Name]]` (or `Other`), child lines are cited plain text, flat sections are headings with
children, and an included manager update is one `Manager update` heading with each draft paragraph as
a plain child block after the other sections. Page creation, old-root delete and new-root insert (with
the manager update) are one composite undo step; undo restores the old content byte-identical or
removes the new root and a newly created page, and redo reapplies. Human blocks elsewhere on the page
stay byte-identical. Two or more roots for the same week refuse before any provider call, write
nothing, leave a `refused` row, and show the duplicate-roots sentence.

Accepted runs update their own `ai_run_log` row: `feature = weekly_review`, `period = YYYY-Www`,
`schedule_period = YYYY-Www`, `subject_id = null`, `billed = true` for provider runs, `source_hash`
over the canonical sent scope (week range, agenda anchor, sorted selected page names, week
days/closes and agenda rows), `output_hash` over the written root including an included manager
update, `accepted_at`, and `complete = true` only
when every proposed line was accepted with `dropped = 0`, `capped_output = 0` and no days dropped by
the budget. A partial subset or a dropped/capped/truncated run records `complete = false` and keeps its
`source_hash`. Before replacing an existing root, its output hash is compared with the last accepted
row's `output_hash` for that week; an edit or no recorded hash shows a warning and requires a second
**Replace the review** confirmation (`Cancel` focused, Esc returns to the result), mirroring day close.

### Manager / 1:1 update draft

**Draft update** lives only in the review sheet before accepting and runs on the currently checked
sheet lines (not the raw reply, not a reread of the written page), producing short plain-text prose
(`Achievements`, `In progress`, `Blockers`, `Asks`) for the user's own paste. It is a second manual
provider call; when `confirm_before_send` is on it shows its own confirm line (`Sending N selected
review lines for YYYY-Www — no journal blocks — to host · model.`) with `Cancel` / `Send draft`; Cancel
or Esc returns to the review result with the checked lines intact and nothing sent. The call shows
`Drafting update…` while running, then a bounded draft panel with read-only selectable text, `Copy`
(`Copied` for 2 s, no provider call), an unchecked-by-default **Include in the review** checkbox, and
the reminder to check names and figures before pasting. `ai.feature.weekly_review.draft_button` hides
the action when off; `draft_tone` is `plain` (default), `formal` or `brief`.

Any line toggle after a draft exists (including a project cascade, or toggling back) marks the draft
stale: the panel title reads `Manager update · draft (out of date)`, the stale warning is announced
once, Include is cleared and disabled, Copy stays available, and the action reads **Draft again**.
Accepting while stale writes the review without the draft. A draft-call error appears inside the draft
panel with the `FetchError` sentence, raw reply Copy when present, and **Try again**; the review body,
checked lines and Accept stay usable. Accepting with a current draft included writes it as the
`Manager update` section in the same accept and undo step; accepting without it, or rejecting the
review, writes no draft anywhere.

### Schedule, pending runs and Settings

`ai.feature.weekly_review.schedule.mode` is `manual` (default) or `weekly` with
`.schedule.day` (default Friday) and `.schedule.time` (default `17:00`). A due weekly run prepares the
due week's sheet in `ai_pending_run` behind the shared pending strip/chooser and never opens a dialog
or writes unreviewed. It is subject to the same backoff, 5-billed-attempt cap, expiry (7 days), badge
(`badge_source = pending_run`) and purge-with-warning rules as day close; a successful provider run
consumes the slot, while `refused`, `failure` and changed empty chunks retry under the shared rules.
Turning the feature or master switch off purges pending weekly sheets with the shared modal while
keeping run history.

Settings rows from the registry schema: `Schedule` (`Manual`/`Weekly`, day Mon–Sun, time `17:00`),
`Week` (`This week`/`Last complete week`), `Input budget` (64 KiB), `Page names sent` (300),
`Per-project progress`, `Achievements`, `Recurring blockers`, `Open commitments`, `Next week`,
`Manager update draft` (off), `Update tone` (`Plain`/`Formal`/`Brief`), `Items per section` (7), and
the model/session overrides. The schedule summary reads `Runs weekly on Friday at 17:00 and sends
without asking.` in weekly mode and `Runs only when you start it.` in manual mode.

## Project digest refresh (#104)

**Project digest** refreshes a named project page's living brief, timeline and `[agent]` tasks from the
journal blocks that explicitly link it, without an external agent. It is off by default and works through
the shared `ai::complete` path, `apply_consolidation`, composite undo and persistence tables.

### Entry points and availability

Available means the master switch and the feature switch are on and `lognotes-ai.json` is valid. On any
named non-date page `PageHeader` shows **Refresh digest** and a `▾` menu (**Expand** menu: `Refresh digest`,
`Full re-synthesis…`, checkable `Include in scheduled refresh`). `/digest`, listed in the slash menu and
shortcuts help only when available on a named page, clears the token like `/close` and opens the sheet with
the block row as focus return. The AI sub-view's Project digest row shows **Refresh all opted-in projects**
and an **Opted-in projects** block (page names, per-project run-log history, Refresh / Full re-synthesis… /
Remove); adding is only from the page menu. Invalid core targets show the journal-day, board or missing-page
hint sentences and write nothing.

### Scope, budget and stale protection

The confirm line names the project, the complete source-day range that fits, that page notes, current digest
and open tasks are included, and `host · model` (never headers, key or path). What leaves the machine is
exactly `Store::project_context`: explicit journal sources (framing, root and human descendants), the page's
human notes, current digest and both task lists. Generated content is never a source; agent tasks alone get
short ids `t1…`, human open tasks none.

`ai.feature.project_digest.budget_kib` (default 64, 16–256, step 8) counts fixed context plus complete source
days oldest-first; the next whole day that does not fit and all later days are deferred (named in the sheet
and counted as `truncated_input {blocks, days}`), never a partial day. `through` is the latest fully sent
day, chosen by the app. Fixed context alone over budget, a single day over budget and full re-synthesis over
budget stop before sending with zero provider calls, explain size/composition and the budget setting, and log
a `refused` row attributed to the current `schedule_period` slot and `subject_id` = page id (backoff applies;
no pending sheet; no billed-cap count). `through` never advances over unsent days.

The reply is validated JSON:

```json
{"brief":{"current_state":[{"text":"…","citations":["b1"]}],"decisions":[],"open_questions":[]},
 "timeline":[{"text":"…","citations":["b1"]}],
 "tasks":[{"text":"…","citations":["b2","b3"]}],
 "close_tasks":[{"id":"t2"}]}
```

The app drops items citing unsent ids, multi-day timeline items (timeline cites exactly one day), unknown
`t`-ids and duplicates, counts `dropped`/`capped_output` (with `max_tasks`), derives each task's `source_day`
as the newest cited day, keeps all cited days for brief items and renders `[[YYYY-MM-DD]]` links. Close tasks
map `t`-ids to `block_id` locally; no fuzzy text matching. An empty proposed brief keeps the existing brief
byte-identical; timeline-only, task-only and close-only runs apply their changes and advance the marker.
Only the unchecked-by-default **Clear the existing brief** control (or the additive MCP `clear_brief: true`)
removes the brief; auto mode never clears. A fully empty effective reply applies nothing, leaves the marker,
logs outcome `empty` (billed), and prepares a pending sheet whose explicit **Mark consolidated through …**
button advances only the marker via the core advance-only path (creating the section when missing, inserting
a missing marker, refusing duplicate sections/markers, refusing non-advancing targets, one undo).

Pending sheets capture the base `last_consolidated`, digest subtree hash and the exact sent chunk hash; on
open and accept the current digest and recomputed chunk are checked, marking the sheet stale and refusing
accept/advance-only when anything changed, while sources after `through` do not stale it. `apply_consolidation`
and the advance-only path reject a backwards `through` for every caller; the MCP `expected_base` object is
optional (absent/null = no check; present must carry both `last_consolidated` and `digest_hash`, else
malformed and refused). Accepting updates the run row with `accepted_at`, `output_hash` over the resulting
digest subtree, `complete` only when no days were deferred and nothing was dropped/capped/omitted; freshness
is the latest accepted row for `(project_digest, through, page id)`. A hand-edited digest or an existing one
with no recorded hash warns and requires the second **Replace the digest** confirmation.

### Modes, schedules, batch refresh and Settings

`ai.feature.project_digest.mode` is `review` (default) or `auto` (apply one undo step without a sheet, still
logged, never clears the brief; manual auto runs report on the note line with `Ctrl+Z undoes it.`). Full
re-synthesis always confirms with its larger scope, even with confirm off or auto. `Refresh all opted-in
projects` makes one provider call per project sequentially with per-project progress and independent failures,
preparing one pending sheet per ready project in review mode; a project that is nothing-new, refused or failed
does not block the rest.

`ai.feature.project_digest.projects` is a JSON list of page ids reconciled on load (missing ids dropped and
reported until Dismiss). Cadence is global (`schedule.mode` `manual`/`daily`/`weekly`, `.schedule.day`,
`.schedule.time` default 08:00) and due runs use `schedule_period` slots (daily date or ISO week `YYYY-Www`)
keyed by page id, distinct from the semantic `through` period: `success` consumes the slot (deferred days
included), `empty` holds it only for its recomputed chunk hash, `refused`/`failure` retry after backoff, a
live pending sheet for the slot makes the project not due, and a not-due tick writes no row and makes no
call. Local nothing-new runs write a local `empty` row with the fixed-context-plus-zero-days chunk hash and no
provider call, holding the slot only for that hash. Review-mode scheduled runs prepare pending sheets behind
the strip/chooser; auto applies behind the scenes. Turning the feature or master switch off purges pending
digest sheets with the shared warning; expiry/purge are logged.

Settings rows rendered from the registry: `Schedule`, `Mode`, `Input budget` (64 KiB), `Brief`, `Timeline`,
`Tasks created`, `Tasks to close`, `Tasks per refresh` (5), plus the model/session overrides. The generic
feature history line is hidden; per-project history lines read `ai_run_log` by `subject_id` (`Last refresh
YYYY-MM-DD: applied, through …, N tasks created` / `marked consolidated through …` / `nothing to consolidate
from N source days` / `nothing new since …` / `refused, …` / `failed`, or `No refreshes yet.`).
