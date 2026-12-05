"""Audit each ablation session for reads outside its copy.

Usage: leak_audit.py <evalroot> <sessions.tsv>
sessions.tsv has one row per run:  <run>\t<opencode session id>

It reads the OpenCode session store (SQLite). A leak is any tool input that points outside the run's
`repo/` and `target/`: an absolute path, a relative `..` path, a `cd`, or a repository path. The check
is intentionally blunt; a path in a command is a choice even when the read failed.
"""

import json
import os
import re
import shlex
import sqlite3
import sys

DB = "/home/fmanso/.local/share/opencode/opencode.db"
MAIN_REPO = "/home/fmanso/Projects/LogNotes"
EVAL_ROOT = "/tmp/opencode/eval"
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


def outside_path(path, run_root, repo, target):
    if path.startswith(run_root) or path.startswith(repo) or path.startswith(target):
        return False
    return path.startswith("/tmp/") or path.startswith("/home/")


def shell_escapes(command, run_root, repo, target):
    """Relative jumps and cd targets that leave the copy."""
    escapes = []
    try:
        words = shlex.split(command)
    except ValueError:
        words = command.split()
    for word in words:
        if word in ("..", "../") or word.startswith("../") or "/../" in word:
            escapes.append(word)
        if word.startswith("cd ") or word == "cd":
            pass
    for match in re.finditer(r"\bcd\s+([^\s;&|]+)", command):
        target_path = match.group(1).strip("\"'")
        if not (target_path.startswith(run_root) or target_path.startswith(repo) or target_path.startswith(target) or target_path == "."):
            escapes.append(f"cd {target_path}")
    if MAIN_REPO in command:
        escapes.append(MAIN_REPO)
    return escapes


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
        run_root = f"{evalroot}/runs/{run}"
        repo = f"{run_root}/repo"
        target = f"{run_root}/target"
        opened, outside, relative, skills = set(), set(), set(), []
        parts = by_session.get(sid, [])
        for part in parts:
            name = part.get("name", "")
            state = part.get("state", {})
            inp = state.get("input", {})
            if name == "skill":
                skills.append(inp.get("id") or inp.get("name") or str(inp))
            for text in strings(inp):
                command = text if (name == "shell" or text.startswith("cd ")) else None
                if command:
                    relative.update(shell_escapes(command, run_root, repo, target))
                for path in re.findall(r"/[^\s\"'`)]+", text):
                    path = path.rstrip(".,:;")
                    if path.startswith(repo):
                        rel = path[len(repo) + 1 :]
                        if DOC.search(rel):
                            opened.add(rel)
                    elif path.startswith(target):
                        continue
                    elif outside_path(path, run_root, repo, target):
                        outside.add(path)
            # A relative path in a file tool resolves against the run copy.
            for key in ("path", "filePath"):
                value = inp.get(key)
                if isinstance(value, str) and not value.startswith("/"):
                    resolved = os.path.normpath(os.path.join(repo, value))
                    if not resolved.startswith(repo):
                        relative.add(value)

        print(f"{run}\ttools={len(parts)}\tskills={','.join(skills) or '-'}")
        print(f"  docs opened: {', '.join(sorted(opened)) or '-'}")
        print(f"  outside paths: {', '.join(sorted(outside)) or '-'}")
        print(f"  relative escapes: {', '.join(sorted(relative)) or '-'}")


if __name__ == "__main__":
    main()
