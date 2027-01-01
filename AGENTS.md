# LogNotes — agent entry point

## Read first

- `architecture.md` — the invariants a change must not break, and the decisions behind them.
- The relevant section of the affected crate's `SPEC.md` (`lognotes-core/SPEC.md` or
  `lognotes-qt/SPEC.md`) — not both files whole, and not the other crate's.
- `docs/conventions.md` for the rules a check enforces.

That is enough context for most changes. Read wider only when the change crosses crates or touches
an invariant.

## How work is shaped

- An issue or PR states: goal, non-goals, risks/invariants touched, acceptance criteria, and how it
  was verified. Templates in `.github/` carry that shape; keep them short.
- A separate design document only for irreversible or dangerous changes: database schema,
  migration, deletion, security surface, or anything cross-cutting. Everything else is designed in
  the issue itself. (OpenSpec was retired in 2026-12 for costing more than it returned; its
  invariants live in `architecture.md`, its full text in Git history.)
- Review is scoped to the diff plus the invariants it touches. One review round is the norm; a
  second only for blockers the first round raised.

## Check your work — tiered gates

Run the cheapest gate that can catch the mistake, and the full set once before a PR:

- **Inner loop** (while iterating): `make check-fast CRATE=<crate>` and
  `make test-fast CRATE=<crate> TEST=<filter>` — one crate, targeted tests. `make lint-fast`
  adds fmt + clippy for that crate. Iterating on core never builds Qt.
- **Before a PR**: `make lint` (fmt, then clippy over every target, driver included) and
  `make test` (every unit test).
- **Only when visible UI changed, or before merge**: `make livetest` — the real window, driven by
  a scripted scenario; use the `verify-lognotes` skill for anything a user can see. The driver
  clippy pass inside `make lint` likewise only matters when Qt or the driver changed; CI already
  skips it on PRs that do not touch `lognotes-qt`.
- `make qml-diagnostics` — the PR gate's offscreen startup-and-hover diagnostics check, failing on
  any QML warning a run prints; `make qml-diagnostics-full` and `make qml-diagnostics-navigation`
  run the full scenarios against an active window (CI drives them under Xvfb with
  `QT_QPA_PLATFORM=xcb`).

Shared build cache across worktrees/agents: `docs/dev-cache.md`.

State exactly which gates ran and which did not, and why. A gate that did not run is not green.

## Conventions

The rules a check enforces live in `docs/conventions.md`. Each names the tool and rule behind it;
follow them, and change that file when you add a rule.

## Shape

- `lognotes-core` — the model, the SQLite store, and queries. Pure Rust, no Qt, testable alone.
- `lognotes-qt` — the cxx-qt bridge, the QML, the app binary, and the local agent server. The only
  crate that links Qt.
- `lognotes-mcp` — the stdio MCP adapter. It never links Qt and never opens the database.
- `lognotes-livetest` — development-only scripted harness driving the real window through the
  `driver` feature of `lognotes-qt` (a library plus the shipped binary). Excluded from the
  workspace default members and from `make test`; built by `make livetest` and the driver clippy
  pass, so app work never compiles the scenario code.

The crate edge is the layering rule: core never sees QML or Qt, and MCP goes through the app.
README's "How it is built" holds the detail.
