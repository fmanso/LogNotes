---
id: lognotes-core
type: module-design
status: active
title: lognotes-core — model, store, and queries
parent: architecture
tags: [rust, sqlite, storage]
---

# lognotes-core

Owns the note model and everything derived from it — pages, blocks, sibling order, link extraction, the
agenda rule — behind one command-and-query surface. It is the only crate that speaks SQL.

## Responsibility

Turn commands into durable state and answer queries from it. It knows nothing about widgets, threads it
did not create, or how a block is drawn. It also reads block text: one markdown scanner answers what a
block links to, how it should look, and which fences a diagram comes from, so the link table and the
rendering cannot disagree.

## Boundary

`lognotes-core` depends on `chrono`, `rusqlite`, and `thiserror`, and on nothing from the workspace. The
crate edge is enforced by `scripts/check-architecture.sh`, which runs in CI and in `make check`.

`Store` is single-threaded by contract: created, used, and dropped on one thread, and not `Sync`. The
compile-fail test on `Store` pins that, and the bridge owns the worker thread that satisfies it.

## Storage conventions

The schema, its triggers, and its migrations live in `lognotes-core/src/store.rs`; `tests/migrations.rs`
pins each version and the rollback of a failed step. Two conventions are deliberate and not obvious from
the DDL:

- **Dates are text in `YYYY-MM-DD`.** Lexicographic order is calendar order, so range predicates stay
  plain string comparisons and no timezone enters the store. `scheduled_date` is independent of `marker`:
  a scheduled block that is not a task is legal, and the agenda rule decides what to list.
- **`block_fts` is an external-content FTS5 table over `block.content`**, kept current by triggers rather
  than by every write path. The `'delete'` command needs the *old* text, which only the trigger has.

## Commands and queries

The public surface is `lognotes-core/src/store.rs`. Every command validates, applies in one transaction,
refreshes the derived rows it touches, and returns the snapshot its caller should render; nothing
half-applied is ever visible. A user action that changes several rows composes its inverse into one undo
entry.

Page creation, starring, visiting, and folding stay outside the undo history. A page is an address, and
opening or starring one is not an edit to a note. The reasoning is in `architecture.md`; the tests in
`tests/journal.rs`, `tests/pages.rs`, and `tests/sidebar.rs` pin the behavior.

`page_blocks` and `agenda` return the same flat, depth-carrying row shape. That is what lets one QML model
render every view, and it is a design choice, not an accident.

## Project consolidation

A project is a named page. Journal blocks that explicitly link it are its sources; a plain mention is not.
The source is the whole root subtree. The project page itself is never a source, so its digest cannot feed
on its own output.

The digest section, the `[agent]` task root, validation, and the one-undo guarantee are specified in
`openspec/specs/project-digest/` and `openspec/specs/agent-tasks/`, and pinned by
`tests/project_digest.rs`. This document does not restate them.

## Ordering keys

Sibling order is a fractional key: a sortable string strictly between two neighbours, no renumbering on
insert. Keys are generated in exactly one place in this crate, and the unique sibling index is the backstop
against a duplicate. Repeated insertion into the same gap lengthens keys; at personal-note scale that is
invisible, and a rebalance is therefore not implemented.

## Markdown and code

`markdown` is the crate's one reading of block text. Spans are style *flags* — dim, bold, italic, strike,
code, heading, link — so nesting composes and a caller picks what to do with each. Syntax marks are their
own dim spans, so a rendered view can drop them while the raw text keeps them. Every character is escaped
when rendered, so nothing a note says can become markup.

`code` is a lexer, not a parser: it never fails, and an unterminated string stops at the end of its line,
so one stray quote cannot paint the rest of a fence. The four colours arrive as `CodeColours` because Qt's
rich text accepts colours inline only.

Offsets are bytes, as Rust slices are. UTF-16 positions are the bridge's business, not this crate's.

## Errors

One typed `Error` enum. Every variant carries enough context to name the offending page or block, and no
input the bridge can pass panics. Dates are validated by round-trip, not by `parse` alone, so `2026-4-3`
cannot become a second spelling of `2026-04-03`.

## Backups, export, and import

`backup_into` copies the live database with `VACUUM INTO` under a temporary name and renames it into
place, so a failure leaves the previous copy untouched. The policy — which names, how many — lives in
`lognotes-qt`.

`export_markdown` and `import_markdown` move a graph through the folder Logseq 0.x reads, and accept the
shapes a real Logseq folder holds. Merge is idempotent; replace-all clears every block first. The round
trip and the edge cases are pinned by `tests/export_import.rs`.
