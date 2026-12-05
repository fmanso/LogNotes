#!/usr/bin/env bash
# The crate edges are the architecture. This runs the edges as a check instead of describing them in prose.
set -uo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root" || exit 2

fail=0
bad() { printf 'FAIL %s\n' "$1"; fail=1; }

metadata="$(cargo metadata --format-version 1 --no-deps)" || exit 2
deps() {
    printf '%s' "$metadata" | python3 -c '
import json, sys
name = sys.argv[1]
for p in json.load(sys.stdin)["packages"]:
    if p["name"] == name:
        print("\n".join(sorted(d["name"] for d in p["dependencies"])))
        break
' "$1"
}

core="$(deps lognotes-core)"
mcp="$(deps lognotes-mcp)"
qt="$(deps lognotes-qt)"

[ "$core" = $'chrono\nrusqlite\nthiserror' ] ||
    bad "lognotes-core must be a leaf with only chrono, rusqlite and thiserror; found: $(echo "$core" | paste -sd, -)"
[ "$mcp" = "serde_json" ] ||
    bad "lognotes-mcp must speak JSON and nothing else; found: $(echo "$mcp" | paste -sd, -)"
for dep in lognotes-qt cxx cxx-qt cxx-qt-lib rusqlite; do
    printf '%s\n' "$mcp" | grep -qx "$dep" && bad "lognotes-mcp must not depend on $dep"
done
printf '%s\n' "$qt" | grep -qx lognotes-core || bad "lognotes-qt must depend on lognotes-core"

grep -rniE 'rusqlite|\.db\b|Connection::open' lognotes-mcp/src >/dev/null &&
    bad "lognotes-mcp must not open or name the database"

[ -f lognotes-qt/driver_shim.cpp ] || bad "the driver shim is missing"
find lognotes-qt -name '*.cpp' ! -name 'driver_shim.cpp' -not -path '*/target/*' | grep -q . &&
    bad "the C++ shim is hand-written only for the driver feature"

[ "$fail" -eq 0 ] && echo "ok   crate edges hold"
exit "$fail"
