# LogNotes — agent entry point

## Read first

- `openspec/specs/` is the behavior contract. Read the relevant `spec.md` before the code it covers, and
  never infer a spec from the code.
- Then `lognotes-core/SPEC.md`, `lognotes-qt/SPEC.md`, `architecture.md`, and `docs/conventions.md`.

## Check your work

- `make lint` — rustfmt, then clippy over every target.
- `make test` — every unit test.
- `make livetest` — the real window, driven by a scripted scenario; use the `verify-lognotes` skill for
  anything a user can see.
- `make qml-diagnostics` — the PR gate's offscreen startup-and-hover diagnostics check, failing on any
  QML warning a run prints; `make qml-diagnostics-full` and `make qml-diagnostics-navigation` run the full
  scenarios against an active window (CI drives them under Xvfb with `QT_QPA_PLATFORM=xcb`).

## Conventions

The rules a check enforces live in `docs/conventions.md`. Each names the tool and rule behind it; follow
them, and change that file when you add a rule.

## Shape

- `lognotes-core` — the model, the SQLite store, and queries. Pure Rust, no Qt, testable alone.
- `lognotes-qt` — the cxx-qt bridge, the QML, the app binary, and the local agent server. The only crate
  that links Qt.
- `lognotes-mcp` — the stdio MCP adapter. It never links Qt and never opens the database.

The crate edge is the layering rule: core never sees QML or Qt, and MCP goes through the app. README's
"How it is built" holds the detail.
