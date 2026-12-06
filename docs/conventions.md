# Conventions

Conventions that a linter enforces. Each one names its rule: `make lint` and CI fail on a violation.

## Tests say what failed

Tests assert with `expect("…")`, which names the step that failed. `unwrap()` survives only in the test files that already use it, under `#[expect(clippy::unwrap_used)]`, and that baseline only shrinks.

Enforced by: clippy · unwrap_used

## Plain identifiers go inside the format string

`format!("blocks={fenced:?}")`, not `format!("blocks={:?}", fenced)`. Expressions such as `x.len()` keep the positional form.

Enforced by: clippy · uninlined_format_args
