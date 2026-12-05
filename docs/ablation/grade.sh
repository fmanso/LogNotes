#!/usr/bin/env bash
# Grade completed ablation runs.
#
# Layout expected under <evalroot>:
#   probe_replace_tree.rs      the hidden probe
#   A/ B/ C/                   pristine condition trees (the same code, different text)
#   runs/<cond><rep>/repo      one agent's copy
#   runs/<cond><rep>/target    its cargo target directory
#
# Usage: docs/ablation/grade.sh <evalroot>
set -uo pipefail

evalroot="${1:?usage: grade.sh <evalroot>}"
probe="$evalroot/probe_replace_tree.rs"
printf 'run\tprobe_ok\tprobe_total\tbaseline_ok\tnew_tests\tpatch_lines\n' >"$evalroot/scores.tsv"

for run in "$evalroot"/runs/*; do
    name="$(basename "$run")"
    cond="${name:0:1}"
    repo="$run/repo"
    target="$run/target"
    pristine="$evalroot/$cond"

    work="$evalroot/patch/$name"
    rm -rf "$work"
    mkdir -p "$work/a" "$work/b"
    cp -a "$pristine/lognotes-core" "$work/a/"
    cp -a "$repo/lognotes-core" "$work/b/"
    (cd "$work" && diff -ruN a b >"$evalroot/$name.patch") || true
    rm -rf "$work"

    cp "$probe" "$repo/lognotes-core/tests/probe_replace_tree.rs"
    (cd "$repo" && CARGO_TARGET_DIR="$target" CARGO_BUILD_JOBS=3 \
        cargo test -p lognotes-core --test probe_replace_tree 2>&1) >"$run/probe.log"
    probe_ok="$(grep -cE '^test .* \.\.\. ok$' "$run/probe.log" || true)"
    probe_total="$(grep -cE '^test .* \.\.\. ' "$run/probe.log" || true)"
    mv "$repo/lognotes-core/tests/probe_replace_tree.rs" "$run/probe.saved"

    (cd "$repo" && CARGO_TARGET_DIR="$target" CARGO_BUILD_JOBS=3 \
        cargo test -p lognotes-core 2>&1) >"$run/tests.log"
    if grep -q '^test result: FAILED' "$run/tests.log"; then
        baseline_ok=0
    else
        baseline_ok=1
    fi

    before="$(grep -rho '#\[test\]' "$pristine/lognotes-core" 2>/dev/null | wc -l)"
    after="$(grep -rho '#\[test\]' "$repo/lognotes-core" 2>/dev/null | wc -l)"
    new_tests="$((after - before))"
    patch_lines="$(wc -l <"$evalroot/$name.patch")"

    printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$name" "$probe_ok" "$probe_total" "$baseline_ok" "$new_tests" "$patch_lines" \
        | tee -a "$evalroot/scores.tsv"
done
