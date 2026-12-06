# Conventions

Conventions that a linter enforces. Each one names its rule: `make lint` and CI fail on a violation.

## Tests say what failed

Tests never call `unwrap()` or `unwrap_err()`. They assert with `expect("…")` or `expect_err("…")`, which names the step that failed.

Enforced by: clippy · unwrap_used

## Plain identifiers go inside the format string

`format!("blocks={fenced:?}")`, not `format!("blocks={:?}", fenced)`. Expressions such as `x.len()` keep the positional form.

Enforced by: clippy · uninlined_format_args

## File names use local time; stored timestamps are UTC

Backup and migration file names are stamped in local time. The stored timestamps go through the store's `now()`, which is the one place that reads the UTC clock.

Enforced by: clippy · disallowed_methods (`chrono::Utc::now`, allowed only in `now()`)
