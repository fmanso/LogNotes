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

## Rust code is rustfmt-formatted

Run `cargo fmt` before committing; the check is format-only and never changes behavior.

Enforced by: cargo fmt · --check (in `make lint`, the pre-commit hook, and CI's Linux job)

## Builds use the pinned toolchain

`rust-toolchain.toml` pins Rust 1.99.1 with `clippy` and `rustfmt`; cargo, the hook and CI install and run that version. `Cargo.toml`'s `rust-version = "1.85"` is the MSRV, not the toolchain a build runs.

Enforced by: rustup · rust-toolchain.toml

## A run prints no QML diagnostics

A driven window must print no warning that carries a `qrc:///…qml:<line>:` location — `TypeError`,
`Cannot read property … of null/undefined`, `Cannot assign to non-existent property`, `Unable to
assign`, `ReferenceError` — because each one is a binding that silently did nothing. The Qt platform
lines the offscreen QPA cannot avoid are allowlisted with a reason in `lognotes-qt/src/livetest.rs`
(`ALLOWED_DIAGNOSTICS`); anything else fails, and the failure prints every offending line.

Enforced by: `make qml-diagnostics` (the PR gate: a deterministic startup-and-hover path with no
keyboard input) and `make qml-diagnostics-full` / `make qml-diagnostics-navigation` (the full main and
navigation scenarios, on push to `main` and other full-CI runs under Xvfb with `QT_QPA_PLATFORM=xcb`,
and in the scheduled GUI workflow) · `the run printed no QML diagnostics` (the last check in every
driven scenario: `--livetest-diagnostics`, `--livetest`, `--livetest-navigation`, `--livetest-scroll`,
and `--livetest-error`)

On Windows `make qml-diagnostics` and `make qml-diagnostics-navigation` run natively through
`scripts/qml-diagnostics.ps1` with Qt's `offscreen` platform plugin and a throwaway TEMP/TMP, opening
no window. `make qml-diagnostics-full` stays POSIX-only because the full keyboard scenario needs an
activated window and the platform font database, which the Windows offscreen plugin does not
provide; on Windows run the visible-window `make livetest` instead. The rest of the checks run on
Windows as `make test`, `make lint` (fmt + clippy + `make spec-coverage`) and `make livetest`;
`make dist` is Linux-only and is replaced by `make release` plus `packaging/windows.ps1`.

## The visible window harness needs an active window

The visible `make livetest` scenario presses window shortcuts and expects Qt to deliver them as
`WindowShortcut`s to the active window. A Wayland compositor does not activate the harness's unmanaged
window, so on native Wayland typing, clicks, screenshots and checks that do not need window activation
pass, while any window-shortcut step is not applicable and cannot run. When a Wayland session has
XWayland (`DISPLAY` set), the `livetest` recipe selects `QT_QPA_PLATFORM=xcb` by default: under XWayland
the window activates and the full scenario passes, and nothing is N/A. Override with
`LIVETEST_PLATFORM=wayland` (or `LIVETEST_PLATFORM=` for Qt's own choice). Without XWayland, run the
scenario under Xvfb (`xvfb-run`, package `xvfb`); the scheduled GUI workflow does that and is unchanged.
The offscreen `make qml-diagnostics` gate needs no active window and is unaffected. The full and
navigation QML diagnostics on pushes to `main` and other full-CI runs also use Xvfb with
`QT_QPA_PLATFORM=xcb`, so their keyboard steps drive an active window instead of dropping keys under
the offscreen plugin.

## Every spec scenario is cited by a test, or listed in the shrinking baseline

A test that proves a scenario carries `// Scenario: <spec> / <requirement> / <scenario>`. A scenario with no test yet lives in `openspec/coverage-baseline.txt`; covering it means deleting its line, and a new scenario must be cited or baselined in the same change.

Enforced by: `make spec-coverage`
