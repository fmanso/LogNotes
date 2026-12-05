---
name: verify-lognotes
description: Drive the real LogNotes desktop window to prove a change works. Use when verifying a feature, a UI or theme change, a storage change, or a regression in this repo. Runs the Qt livetest harness, captures screenshots and a PASS/FAIL log, and checks SQLite side effects beside what the screen shows.
---

# Verify LogNotes

LogNotes is a Qt 6 desktop app. The only honest proof of behavior is the real window, driven through Qt's
own event path. The repo ships that harness as `lognotes-qt/src/livetest.rs`, reached with
`make livetest`. This skill wraps it so a run leaves a log and screenshots an agent can cite.

Read [`features/README.md`](features/README.md) once. It maps each feature to the labels and shots in the
one fixed scenario.

## Run

```bash
.opencode/skills/verify-lognotes/scripts/doctor.sh      # read-only preconditions
.opencode/skills/verify-lognotes/scripts/verify.sh      # full scenario, log and shots archived
```

`verify.sh [output-dir]` runs from the repo root, tees the log, copies every screenshot, and writes
`summary.txt`. The default output is `${TMPDIR:-/tmp}/lognotes-verify/<timestamp>`. The run takes about
two to three minutes, uses a fresh database under `${TMPDIR:-/tmp}/lognotes-livetest`, and never reads the
user's real graph.

If `systemd-run` is unavailable, `make livetest` expands to:

```bash
QSG_RENDER_LOOP=basic CARGO_BUILD_JOBS=6 cargo run -p lognotes-qt --features driver -- --livetest
```

`QSG_RENDER_LOOP=basic` is not optional: without it, `grabWindow` can crash while taking a screenshot.

There is no readiness banner. The first check is `PASS the window is on screen`; a panic before it means
the QML window failed to load. A failed check increments a counter and the run continues; a panic stops
the run at that line, and a partial log is still evidence for the steps it reached.

## Evidence

The log has two line shapes.

```text
PASS the page created by the link can be opened from search: rows=6
shot 16-page-view: ok (/tmp/lognotes-livetest/shots/16-page-view.png)
```

A proof cites the labels, the shot file, and the stored value in the detail. `all steps passed` on its
own is not a proof of a specific feature. Open the screenshot and read the PASS line. For a storage change,
quote the database value, such as `depths=[0, 1]`.

Artifacts from an earlier run are stale after a code change. Re-run before claiming the change works.

## Cleanup

The harness exits on its own and `verify.sh` leaves no process behind. Two livetests share and wipe
`${TMPDIR:-/tmp}/lognotes-livetest`; the doctor refuses to start while one is running. If a run hangs,
stop the process you started. Do not kill by process name, and do not delete the output directory while
it is the only evidence.
