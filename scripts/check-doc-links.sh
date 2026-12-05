#!/usr/bin/env bash
# Relative links in agent-facing docs must resolve, or a trimmed pointer is just a dead end.
set -uo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root" || exit 2

python3 - <<'PY'
import glob
import pathlib
import re
import sys

files = [
    "AGENTS.md",
    "README.md",
    "architecture.md",
    "goal-and-requirements.md",
    "lognotes-core/SPEC.md",
    "lognotes-qt/SPEC.md",
]
files += glob.glob("openspec/specs/*/*.md")
files += glob.glob(".opencode/skills/**/*.md", recursive=True)

missing = []
for name in sorted(set(files)):
    path = pathlib.Path(name)
    if not path.exists():
        continue
    for target in re.findall(r"\[[^\]]*\]\(([^)]+)\)", path.read_text()):
        target = target.split("#", 1)[0].strip()
        if not target or re.match(r"^[a-z]+:", target):
            continue
        resolved = (path.parent / target).resolve()
        if not resolved.exists():
            missing.append(f"{name}: {target}")

for problem in missing:
    print("FAIL missing link target", problem)
print(f"{'FAIL' if missing else 'ok  '} {len(missing)} dead links in agent-facing docs")
sys.exit(1 if missing else 0)
PY
