#!/usr/bin/env bash
# Prints the notes of a version from CHANGELOG.md (body of its section, without the title).
# Fails when there is no such section or it holds no point ("- ").
# Usage: scripts/release-notes.sh <X.Y.Z>   or, for what the next release will say:
#        scripts/release-notes.sh next
set -euo pipefail

cd "$(dirname "$0")/.."

[[ $# -eq 1 ]] || { echo "usage: scripts/release-notes.sh <X.Y.Z>|next" >&2; exit 2; }
title="$1"
[[ "$title" != next ]] || title="À venir"

# Whole names are compared (0.9.1 is not 0.9.10); blank lines at both ends go.
notes="$(awk -v title="$title" '
    /^## / { name = $0; sub(/^## /, "", name); sub(/ — .*$/, "", name); inside = (name == title); next }
    inside && (NF || started) { started = 1; print }' CHANGELOG.md)"

if ! grep -q '^- ' <<<"$notes"; then
    echo "error: no point under \"## $title\" in CHANGELOG.md (rules: docs/ai/changelog.md)" >&2
    exit 1
fi
printf '%s\n' "$notes"
