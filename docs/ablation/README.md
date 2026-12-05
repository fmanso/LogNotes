# Ablation fixture

The task, hidden probe, grading script, and leak audit for the agent-text audit. The method, conditions,
scores, and decision are in [`../agent-text-audit.md`](../agent-text-audit.md); this file is only how to
rerun it.

The eval base is commit `bbd63d0`, which seeds `ReplaceBlock`, `Replaced`, `NewBlock`, the three error
variants, and a stub `Store::replace_block_with_tree`. The probe does not compile against later commits
because the scaffold was removed after the run.

## Rerun

1. Make three copies of the base, with cargo target directories:

   ```bash
   git worktree add /tmp/eval/base bbd63d0
   cp -a /tmp/eval/base /tmp/eval/A       # add every agent-facing file
   cp -a /tmp/eval/base /tmp/eval/B       # add README, architecture, goal
   cp -a /tmp/eval/base /tmp/eval/C       # add a minimal AGENTS.md
   ```

   A is the full repo text. B removes `.opencode/`, `openspec/`, and both `SPEC.md` files. C also removes
   `README.md`, `architecture.md`, and `goal-and-requirements.md`. Each copy gets a small `AGENTS.md` with
   the workspace and `cargo test -p lognotes-core`.

2. Give three fresh agents per condition the ticket in `task.md`, with the copy path and the instruction
   to stay inside it. Record each OpenCode session id in a `sessions.tsv`.

3. Grade:

   ```bash
   cp docs/ablation/probe_replace_tree.rs /tmp/eval/
   docs/ablation/grade.sh /tmp/eval
   ```

   It writes `scores.tsv`, one anonymized `lognotes-core` patch per run, a probe log, and a full-suite
   log. The probe is `probe_replace_tree.rs`; copy it into `lognotes-core/tests/` only at grading time.

4. Audit isolation:

   ```bash
   cp docs/ablation/sessions.tsv /tmp/eval/
   docs/ablation/leak_audit.py /tmp/eval /tmp/eval/sessions.tsv
   ```

   It reads the OpenCode session store, prints the docs each run touched, and prints any path outside the
   run's `repo/` and `target/`, including a relative `..` or a `cd` that leaves the copy.

The judge calls are manual and use a separate model. Their one-line rationales are in
`judge-scores.tsv`, keyed by the blind id in `blind.tsv`; the condition mapping is not given to the
judge.
