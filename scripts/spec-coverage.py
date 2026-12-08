#!/usr/bin/env python3
"""Fail when a spec scenario has no test citation, or a citation outlives its scenario.

A test that proves a scenario carries one line:

    // Scenario: note-storage / The database lives in local application data / Linux data location

Scenarios with no test yet live in `openspec/coverage-baseline.txt`, one key per line. The baseline
only shrinks: covering a scenario means deleting its line, and adding a scenario means citing it or
baselining it in the same change.

No contradiction rule: every citation claims the same thing ("a test proves this scenario"). Duplicate
citations are independent proof, so there is no second claim to call incompatible. Detecting a test
that asserts the opposite of its scenario would need to execute it and read its assertions; that is
`cargo test`'s job, not this script's.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SPECS = ROOT / "openspec" / "specs"
BASELINE = ROOT / "openspec" / "coverage-baseline.txt"
SCAN = [
    ROOT / "lognotes-core" / "src",
    ROOT / "lognotes-core" / "tests",
    ROOT / "lognotes-qt" / "src",
    ROOT / "lognotes-mcp" / "src",
]

REQUIREMENT = re.compile(r"^### Requirement: (.+?)\s*$")
SCENARIO = re.compile(r"^#### Scenario: (.+?)\s*$")
CITATION = re.compile(r"^\s*//\s*Scenario:\s*(.+?)\s*$")
SEPARATOR = " / "


def squeeze(text: str) -> str:
    return " ".join(text.split())


def key(spec: str, requirement: str, scenario: str) -> tuple[str, str, str]:
    return (squeeze(spec), squeeze(requirement), squeeze(scenario))


def parse_specs() -> tuple[dict[tuple[str, str, str], Path], dict[str, list[str]]]:
    """Every scenario key, and the scenario count per spec."""
    scenarios: dict[tuple[str, str, str], Path] = {}
    counts: dict[str, list[int]] = {}
    for path in sorted(SPECS.glob("*/spec.md")):
        spec = path.parent.name
        requirement = None
        counts[spec] = [0, 0]
        for line in path.read_text(encoding="utf-8").splitlines():
            found = REQUIREMENT.match(line)
            if found:
                requirement = found.group(1)
                counts[spec][1] += 1
                continue
            found = SCENARIO.match(line)
            if found:
                if requirement is None:
                    raise SystemExit(f"{path}: scenario before any requirement: {found.group(1)}")
                k = key(spec, requirement, found.group(1))
                if k in scenarios:
                    raise SystemExit(f"{path}: duplicate scenario key: {' / '.join(k)}")
                scenarios[k] = path
                counts[spec][0] += 1
    return scenarios, {spec: value[0] for spec, value in counts.items()}


def split_key(text: str, where: str) -> tuple[str, str, str]:
    parts = text.split(SEPARATOR)
    if len(parts) != 3 or not all(part.strip() for part in parts):
        raise SystemExit(
            f"{where}: expected 'spec / requirement / scenario', got {text!r}"
        )
    return key(*parts)


def main() -> int:
    scenarios, per_spec = parse_specs()
    covered: dict[tuple[str, str, str], list[str]] = {}
    problems: list[str] = []

    for root in SCAN:
        for path in sorted(root.rglob("*.rs")):
            for number, line in enumerate(
                path.read_text(encoding="utf-8").splitlines(), start=1
            ):
                found = CITATION.match(line)
                if not found:
                    continue
                where = f"{path.relative_to(ROOT)}:{number}"
                k = split_key(found.group(1), where)
                if k not in scenarios:
                    problems.append(
                        f"{where}: citation names a scenario that does not exist: "
                        f"{' / '.join(k)}"
                    )
                    continue
                covered.setdefault(k, []).append(where)

    baseline: set[tuple[str, str, str]] = set()
    if BASELINE.exists():
        for number, line in enumerate(
            BASELINE.read_text(encoding="utf-8").splitlines(), start=1
        ):
            text = line.strip()
            if not text or text.startswith("#"):
                continue
            where = f"{BASELINE.relative_to(ROOT)}:{number}"
            k = split_key(text, where)
            if k not in scenarios:
                problems.append(
                    f"{where}: baseline names a scenario that does not exist: {' / '.join(k)}"
                )
                continue
            if k in baseline:
                problems.append(f"{where}: duplicate baseline entry: {' / '.join(k)}")
                continue
            baseline.add(k)
            if k in covered:
                problems.append(
                    f"{where}: baseline entry is covered; delete its line: {' / '.join(k)}"
                )

    for k in scenarios:
        if k not in covered and k not in baseline:
            problems.append(
                f"uncovered scenario: {' / '.join(k)} "
                "(cite it, or add it to openspec/coverage-baseline.txt)"
            )

    covered_count = sum(1 for k in scenarios if k in covered)
    baseline_count = len([k for k in baseline if k in scenarios])
    stale = len(problems)

    if problems:
        for problem in problems:
            print(f"FAIL {problem}")
    else:
        for spec in sorted(per_spec):
            total = per_spec[spec]
            hit = sum(1 for k in scenarios if k[0] == spec and k in covered)
            base = sum(1 for k in scenarios if k[0] == spec and k in baseline)
            print(f"{spec}: {hit} covered, {base} baselined, {total} scenarios")
        print(
            f"spec coverage: {covered_count} covered, {baseline_count} baselined, "
            f"{len(scenarios)} scenarios"
        )
    if stale:
        print(f"spec coverage: {stale} problem(s)")
    return 1 if stale else 0


if __name__ == "__main__":
    sys.exit(main())
