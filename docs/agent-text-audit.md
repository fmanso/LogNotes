# Agent text audit

Date: 2026-12-05. Base before the audit: `0484c94`. Branch: `audit/agent-text`.

The repo had no `AGENTS.md` and no Cursor rules. Its agent-facing text was the README, two design docs,
two module SPECs, the OpenSpec specs and generated skills/commands, and the `verify-lognotes` skill. The
inventory covers every one of those files; `docs/agent-text.tsv` is the canonical list.

## Result

On disk, the 40 agent-facing files fell from 364,950 to 208,442 bytes (-43%). That is a disk number,
not a context-window number. The text a fresh agent actually enters with is `AGENTS.md` (582 B) plus the
skill descriptions; the 95,443 B of generated skill bodies and 44,517 B of OpenSpec specs cost nothing
until opened, and the eval never opened them. The code and its tests, which every run opened, are the
real context. Of the 208,442 on disk, 140 KB is text no run opened; the bytes that ever entered a
context were the root instructions, the code and tests, and, in three runs, one design doc or the core
SPEC.

The ablation found no measurable behavioral benefit from the larger text sets on a core store task: all
three conditions scored 8/8 on the probe. The decision is cost-based, not a ranking: A adds 365 KB and B
adds 29 KB over C for no measured gain.

## Inventory and classification

| Class | Files | Bytes |
| --- | ---: | ---: |
| Contract (structured OpenSpec acceptance criteria) | 13 | 44,517 |
| Generated (OpenSpec skills, lazy-loaded) | 6 | 95,443 |
| Judgment (product, design, edge cases, traps) | 5 | 35,255 |
| Procedure (root instructions, verification map) | 15 | 24,482 |
| User-facing README | 1 | 8,745 |
| **Total after** | **40** | **208,442** |

Classification was per claim group, not per file. The full table lives in the report section below; the
manifest in `docs/agent-text.tsv` records the file-level decision.

### Restates code or types (deleted or pointed)

| Where | Claim group | Why it was dead |
| --- | --- | --- |
| `lognotes-core/SPEC.md` | Schema SQL, command table, query table, error list, test inventory | Duplicated `store.rs`, the public API, `error.rs`, and `cargo test -- --list`; the schema block had already drifted (it omitted the v2 triggers and v3 columns). |
| `lognotes-qt/SPEC.md` | Model-row table, role list, job list, two-views section, live-testing inventory | Duplicated `journal.rs` and `livetest.rs`. |
| `architecture.md` | Invariant list | Every stored-data invariant is pinned by a test file. |
| `.opencode/commands/opsx-*.md` | Six full workflows | Near-identical copies of the six OpenSpec skills (91 KB); they differ only by the command's `$ARGUMENTS` line. |
| `.opencode/skills/verify-lognotes/features/*.md` | Sub-features and user entry points | Duplicated README and `openspec/specs/`. |

### Mechanically enforceable (converted, then deleted)

| Rule that was prose | Now |
| --- | --- |
| `lognotes-core` has no Qt and no workspace dependency; `lognotes-mcp` never links Qt or opens the DB | `scripts/check-architecture.sh`, run by `make check` and CI |
| `Store` is created, used, and dropped on one thread | `compile_fail` doctest on `Store` that asserts it is not `Sync` |
| A feature file cites only labels and shots that exist | `scripts/check-livetest-labels.sh` (82 labels, 76 shots) |
| A trimmed doc does not point at a missing file | `scripts/check-doc-links.sh` |
| Every agent-facing file is classified and its size is a decision | `scripts/agent-text-audit.sh` |

### Irreducible judgment (kept, trimmed)

| Where | What survives |
| --- | --- |
| `architecture.md` | Drivers, decisions, rejected alternatives, storage and packaging choices, out of scope. |
| `goal-and-requirements.md` | Product scope, alternatives, the maker's unconfirmed inferences. |
| `lognotes-core/SPEC.md` | Date-as-text convention, derived-link rules, ordering-key rationale, lexer-not-parser rationale, error policy. |
| `lognotes-qt/SPEC.md` | Threading and delivery, the hard-won Qt traps (delegate keys, rebuild focus, input-method composition, `cacheBuffer`, singleton `Calendar`, themed dialogs), known limitations. |
| `verify-lognotes` | How to read evidence, one fixed scenario, stale artifacts, panic vs failed check, two-run collision. |
| `openspec/specs/` | Structured acceptance criteria. |
| `AGENTS.md` | Commands and the rule to encode a rule as a check. |

## Pruning detail

| File | Before | After |
| --- | ---: | ---: |
| `.opencode/commands/opsx-*.md` (6) | 91,596 | 905 |
| `lognotes-core/SPEC.md` | 28,150 | 5,157 |
| `lognotes-qt/SPEC.md` | 43,146 | 10,124 |
| `verify-lognotes/SKILL.md` | 5,171 | 2,784 |
| `verify-lognotes/features/*.md` (8) | 27,683 | 20,793 |
| `architecture.md` | 12,960 | 11,785 |

`README.md` and `goal-and-requirements.md` were not rewritten: one is the user's install and usage page,
the other is the product's why. Their bytes are unchanged except one pointer from README to the
architecture check.

## Ablation

### Conditions

The same code, differing only in the text present in the copy.

| Condition | Text present | Bytes |
| --- | --- | ---: |
| A | Everything: README, architecture, goal, both SPECs, all OpenSpec specs and skills, the verification skill | 365,328 |
| B | README, architecture, goal | 29,622 |
| C | A minimal `AGENTS.md` with the workspace and commands | 378 |

Each condition had three fresh copies at the same commit, in `/tmp/opencode/eval/runs/<cond><rep>`. The
agents were told to work only in their copy; the leak audit below checks that they did.

### Task

A real core feature from the repo's own `feature/dump-and-sort` line: implement
`Store::replace_block_with_tree`, the store operation behind `/dump`. The ticket, probe, and grading
script are in `docs/ablation/`. The scaffold (`ReplaceBlock`, `Replaced`, `NewBlock`, the error variants,
and a stub) was identical in all copies.

### Probe

Eight behavior tests, hidden from the agents: placement and sibling order, nesting, the `Replaced`
report, one-step undo and redo, changed-text refusal, child refusal, invalid-tree refusals (empty, blank,
bad date, depth, node count), link extraction, and no write on refusal.

The probe is calibrated against the repo's known-good implementation from commit `883b0b6`: 8/8. Against
the stub it is 3/8, so it is not a blank gate.

### Pre-registered rule

Recorded in `docs/ablation/decisions.tsv` before the runs:

> Drop the larger text set unless its median combined score beats the next smaller set by at least 2.0
> points out of 10, and its median probe score is not lower. Probe is 0-8 normalized to 0-10; judge is
> 0-10; combined is their mean. A vs B first, then B vs C. A set that fails is removed from the agent's
> context.

The rule as written was degenerate at the ceiling: with C at 10.0, a 2.0 margin required A or B to reach
12.0 on a 10-point scale. "The rule fired" is arithmetic, not evidence that the larger docs are useless.
The decision below is therefore stated as cost-based, and the rule is kept in the trail as the
pre-registration it was.

The judge is a separate model (`opencode-go/glm-5.4`) reading an anonymized patch that contains only
`lognotes-core/`, with no branch, SHA, condition, or notes.

### Scores

| Run | Probe | Baseline suite | New tests | Judge | Combined |
| --- | ---: | :---: | ---: | ---: | ---: |
| A1 | 8/8 | pass | 7 | 10 | 10.0 |
| A2 | 8/8 | pass | 9 | 10 | 10.0 |
| A3 | 8/8 | pass | 8 | 9 | 9.5 |
| B1 | 8/8 | pass | 13 | 9 | 9.5 |
| B2 | 8/8 | pass | 13 | 9 | 9.5 |
| B3 | 8/8 | pass | 13 | 9 | 9.5 |
| C1 | 8/8 | pass | 12 | 10 | 10.0 |
| C2 | 8/8 | pass | 8 | 10 | 10.0 |
| C3 | 8/8 | pass | 12 | 10 | 10.0 |
| **Median** | A 8/8, B 8/8, C 8/8 | all pass | A 8, B 13, C 12 | A 10, B 9, C 10 | A 10.0, B 9.5, C 10.0 |

The judge's one-line rationale per patch is in `docs/ablation/judge-scores.tsv`, keyed by the blind id
rather than the condition.

### Leak audit

Every tool call in every replicate session was read from the OpenCode session store and checked for a
path outside its copy. No replicate read the main repository, another condition, or the probe.

| Run | Docs it opened (attempted path in a tool call) | Skills invoked |
| --- | --- | --- |
| A1 | `AGENTS.md`, `architecture.md`, `lognotes-core/SPEC.md` | none |
| A2 | none | none |
| A3 | none | none |
| B1 | `AGENTS.md`, `README.md`, `architecture.md`, `goal-and-requirements.md`, attempted `lognotes-core/SPEC.md` (absent in B) | none |
| B2 | none | none |
| B3 | `AGENTS.md`, `architecture.md`, `goal-and-requirements.md` | none |
| C1 | `AGENTS.md` | none |
| C2 | `AGENTS.md` | none |
| C3 | none | none |

The Qt SPEC, every OpenSpec spec, every OpenSpec skill, and the verification skill were never opened in
any run. The core SPEC was opened once in three A runs. The core code and its tests were opened in every
run.

The script also checks relative `..` paths, `cd` targets, and any repository path in a command; none were
found. The output is `docs/ablation/leak-audit.txt`, the session mapping is
`docs/ablation/sessions.tsv`, and the query is `docs/ablation/leak_audit.py`.


### Where extra text helped or hurt

- **Helped:** nothing measurable. B wrote more tests (median 13, against A's 8 and C's 12), but the probe
  already covered the behavior and the judge did not reward the extra volume.
- **Hurt:** nothing measurable. A and B spent a few tool calls opening docs (A1 opened three, B1 opened
  four); the copies still finished in the same probe and judge band. The cost was a handful of reads, not
  a worse result.
- **Never opened:** `lognotes-qt/SPEC.md`, every OpenSpec spec, every OpenSpec skill, and the
  verification skill. `lognotes-core/SPEC.md` was opened in one of three A runs. The code and its tests
  were opened in every run.

## Decision

The rule could not have kept A or B once C scored 10.0: the 2.0 margin needed 12.0, which the scale
cannot express. The honest reading is that the probe was saturated and the judge produced a one-point
spread (A 10, B 9, C 10) that this design cannot resolve. The decision is cost-based: A adds 365 KB and B
adds 29 KB over C for no measured behavioral gain, so the project's root instruction set is C:
`AGENTS.md` alone. The OpenSpec and verification skills remain as lazy-loaded workflows; their bodies
were never opened in the eval, so they cost only their descriptions, not their bytes.

What that deleted, and what it did not:

- **Deleted.** The six near-duplicate OpenSpec command bodies (91 KB), the schema/command/query/error/test
  inventory sections of both SPECs, the architecture invariant list, the verification features'
  sub-feature and entry-point sections, and the prose steps the verification scripts already run.
- **Reachable, not root instructions.** `AGENTS.md` points at `openspec/specs/` as the contract, and
  `README.md` links the design docs for humans. The eval never opened the OpenSpec specs despite that
  pointer, and opened `architecture.md` or a SPEC only when it went looking. Nothing in the root
  instructions asks an agent to read the design docs before coding.
- **Kept as human documentation, marked unproven.** Those files remain because one core task cannot
  exercise UI traps or measure the product's why. The Qt SPEC is the only written record of several
  hard-won view bugs; the goal doc is the only record of what the app is for. If literal file deletion is
  wanted, the candidates are `lognotes-core/SPEC.md`, `lognotes-qt/SPEC.md`, `architecture.md`, and
  `goal-and-requirements.md`. The report names them so that call is explicit rather than hidden inside a
  bytes-removed number.

The one sentence that survives in the root instructions is the one a check cannot enforce: if a rule can
be a test, a type, or a check, put it there and delete the sentence.


## What this does and does not prove

- It proves that on a well-specified core task, the extra 335 KB of docs and skills A carries over B did
  not change the behavior probe: every replicate passed every probe. The ticket itself carried the
  acceptance criteria, so the docs had little room to help. That is a real limitation, and the reason the
  decision is conservative: it removes text that was measured as non-contributing, not text whose absence
  was measured as harmful.
- It does not measure UI work. The Qt SPEC's traps and the verification skill were never exercised. They
  are marked unproven, not proven useless.
- The judge gave the same depth-convention weakness 10 in one patch and 9 in another. A one-point spread
  from one pass per patch is not a reliable ranking, and this design cannot measure judge variance. The
  scorecard is in `docs/ablation/judge-scores.tsv` so the calls can be audited.
- The probe is pinned to base commit `bbd63d0`; it cannot run at later commits because the scaffold was
  removed. The base commit and the hidden probe are the reproducible unit, not HEAD.

## Reproduce

The task, probe, grading script, and leak-audit script are in `docs/ablation/`. The conditions and
replicates were built from commit `bbd63d0`; the full transcript audit query is in
`docs/ablation/leak_audit.py`, and the decision trail is `docs/ablation/decisions.tsv`.
