#!/usr/bin/env bash
# Inventory of the text an agent may read. Fails when a scoped file is unclassified or its size drifts,
# so a new doc cannot slip in without a decision about what it replaces.
set -uo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root" || exit 2
manifest="docs/agent-text.tsv"

scoped() {
    {
        for f in AGENTS.md CLAUDE.md .cursorrules; do
            [ -e "$f" ] && printf '%s\n' "$f"
        done
        find . -maxdepth 4 -name '*.mdc' -not -path './target/*' 2>/dev/null
        printf '%s\n' README.md architecture.md goal-and-requirements.md
        printf '%s\n' lognotes-core/SPEC.md lognotes-qt/SPEC.md
        find openspec/specs -name '*.md'
        find .opencode/skills -name 'SKILL.md'
        find .opencode/skills/verify-lognotes/features -name '*.md'
        find .opencode/commands -name '*.md' 2>/dev/null
    } | sort -u
}

if [ "${1:-}" = "--update" ]; then
    tmp="$(mktemp)"
    {
        head -1 "$manifest"
        scoped | while read -r f; do
            [ -e "$f" ] || continue
            old="$(awk -F'\t' -v p="$f" '$1 == p { print $4 "\t" $5 "\t" $6; exit }' "$manifest")"
            [ -n "$old" ] || old="$(printf 'unclassified\tkeep\tNeeds a decision.')"
            printf '%s\t%s\t%s\t%s\n' "$f" "$(wc -c <"$f")" "$(wc -l <"$f")" "$old"
        done
    } >"$tmp"
    mv "$tmp" "$manifest"
fi

fail=0
listed="$(mktemp)"
while IFS=$'\t' read -r path bytes _lines class action _note; do
    [ "$path" = "path" ] && continue
    printf '%s\n' "$path" >>"$listed"
    if [ ! -e "$path" ]; then
        printf 'FAIL listed but missing: %s\n' "$path"
        fail=1
        continue
    fi
    case "$class" in
        restates|enforceable|judgment|contract|generated|procedure|user) ;;
        *) printf 'FAIL unclassified: %s (class=%s)\n' "$path" "$class"; fail=1 ;;
    esac
    case "$action" in
        keep|trim|delete) ;;
        *) printf 'FAIL no action: %s (action=%s)\n' "$path" "$action"; fail=1 ;;
    esac
    now="$(wc -c <"$path")"
    if [ "$now" -ne "$bytes" ]; then
        printf 'FAIL size drift: %s is %s bytes, manifest says %s (run --update after the decision)\n' "$path" "$now" "$bytes"
        fail=1
    fi
done <"$manifest"

while read -r f; do
    grep -qxF "$f" "$listed" || { printf 'FAIL unclassified: %s\n' "$f"; fail=1; }
done < <(scoped)
rm -f "$listed"

awk -F'\t' 'NR > 1 { b[$4] += $2; n[$4]++ } END {
    for (c in b) printf "%-12s %3d files %8d bytes\n", c, n[c], b[c];
}' "$manifest" | sort

total="$(awk -F'\t' 'NR > 1 { b += $2 } END { print b }' "$manifest")"
printf '%-12s %3d files %8d bytes\n' total "$(($(wc -l <"$manifest") - 1))" "$total"
exit "$fail"
