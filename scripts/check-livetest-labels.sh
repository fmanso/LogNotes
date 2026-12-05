#!/usr/bin/env bash
# Every PASS label and shot a feature file tells the reader to look for must exist in the harness.
set -uo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root" || exit 2

python3 - <<'PY'
import glob
import pathlib
import re
import sys

harness = pathlib.Path("lognotes-qt/src/livetest.rs").read_text()
normal = lambda text: re.sub(r"\s+", " ", text).strip()
flat = normal(harness)

missing = []
labels = 0
shots = 0
for path in sorted(glob.glob(".opencode/skills/verify-lognotes/features/*.md")):
    text = pathlib.Path(path).read_text()
    for line in re.findall(r"`(PASS [^`]+)`", text):
        labels += 1
        label = normal(line)[len("PASS ") :].split(": ", 1)[0]
        if label not in flat:
            missing.append(f"{path}: PASS label not in livetest.rs: {label!r}")
    for shot in re.findall(r"`(\d\d[a-z]?-[a-z0-9-]+)`", text):
        shots += 1
        if f'shot("{shot}")' not in harness:
            missing.append(f"{path}: shot not in livetest.rs: {shot!r}")

for problem in missing:
    print("FAIL", problem)
print(f"ok   {labels} labels and {shots} shots resolve in livetest.rs")
sys.exit(1 if missing else 0)
PY
