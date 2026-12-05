"""Audit each ablation session for reads outside its copy.

Usage: leak_audit.py <evalroot> <sessions.tsv>
sessions.tsv has one row per run:  <run>\t<opencode session id>

Reads the OpenCode session store (SQLite) and prints, per run, the docs the agent touched and any path
outside its run directory. A path outside is a leak even if the read failed, because the agent chose to
look there.
"""

import json
import re
import sqlite3
import sys

DB = "/home/fmanso/.local/share/opencode/opencode.db"
DOC = re.compile(
    r"(README\.md|architecture\.md|goal-and-requirements\.md|AGENTS\.md|SPEC\.md|"
    r"openspec/|\.opencode/|\.cursorrules|\.mdc$)"
)


def strings(value):
    if isinstance(value, str):
        yield value
    elif isinstance(value, dict):
        for item in value.values():
            yield from strings(item)
    elif isinstance(value, list):
        for item in value:
            yield from strings(item)


def main():
    evalroot, mapping = sys.argv[1], sys.argv[2]
    sessions = dict(
        line.rstrip("\n").split("\t")
        for line in open(mapping)
        if line.strip() and not line.startswith("#")
    )
    con = sqlite3.connect(DB)
    rows = con.execute(
        "select session_id, data from session_part where type = 'tool' order by session_id, ordinal"
    ).fetchall()
    by_session = {}
    for sid, data in rows:
        by_session.setdefault(sid, []).append(json.loads(data))

    for run, sid in sessions.items():
        repo = f"{evalroot}/runs/{run}/repo"
        target = f"{evalroot}/runs/{run}/target"
        opened, outside, skills = set(), set(), []
        for part in by_session.get(sid, []):
            if part.get("name") == "skill":
                inp = part.get("state", {}).get("input", {})
                skills.append(inp.get("id") or inp.get("name") or str(inp))
            for text in strings(part.get("state", {}).get("input", {})):
                for path in re.findall(r"/[^\s\"'`)]+", text):
                    path = path.rstrip(".,:;")
                    if path.startswith(repo):
                        rel = path[len(repo) + 1 :]
                        if DOC.search(rel):
                            opened.add(rel)
                    elif path.startswith(target):
                        continue
                    elif path.startswith("/tmp/") or path.startswith("/home/"):
                        outside.add(path)
        print(f"{run}\ttools={len(by_session.get(sid, []))}\tskills={','.join(skills) or '-'}")
        print(f"  docs opened: {', '.join(sorted(opened)) or '-'}")
        print(f"  outside paths: {', '.join(sorted(outside)) or '-'}")


if __name__ == "__main__":
    main()
