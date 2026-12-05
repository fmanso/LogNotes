# LogNotes

Rust workspace with a Qt Quick window. `lognotes-core` is the model and SQLite store; `lognotes-qt` is the
cxx-qt bridge and QML app; `lognotes-mcp` is the stdio agent adapter.

`make test` runs every unit test. `make check` runs the crate edges, the verification-label map, and the
agent-text inventory. `make livetest` drives the real window and is the only proof of UI behavior.

Behavior contracts are in `openspec/specs/`. Do not restate code, schema, or test inventories in prose.
If a rule can be a test, a type, or a check, put it there and delete the sentence.
