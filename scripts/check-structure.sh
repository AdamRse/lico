#!/usr/bin/env bash
# Keeps the repo easy to navigate (run by scripts/check.sh): every source file starts with a
# header and stays under MAX_LINES, and the files and decisions named in the docs exist.
set -euo pipefail

cd "$(dirname "$0")/.."

MAX_LINES=450
errors=0
fail() { echo "$1"; errors=1; }

while read -r file; do
    [[ "$(head -c2 "$file")" == "//" ]] || fail "$file: no header comment (purpose, main types)"
    lines="$(wc -l <"$file")"
    ((lines <= MAX_LINES)) || fail "$file: $lines lines, split it (max $MAX_LINES)"
done < <(find crates \( -name '*.rs' -o -name '*.slint' \) | sort)

# Paths written as `like/this.rs` in the living docs (roadmap.md and decisions are history).
docs=(AGENTS.md docs/ai/{backlog,code-map,conventions,design,release,stack,workflow}.md)
while IFS=: read -r doc path; do
    compgen -G "$path" >/dev/null || fail "$doc: \`$path\` does not exist"
done < <(grep -oHE '`(crates|scripts|docs|packaging|i18n)/[A-Za-z0-9_./*-]+`' "${docs[@]}" | tr -d '`' | sort -u)

while IFS=: read -r file id; do
    grep -qr "^## $id " docs/ai/decisions || fail "$file: decision $id does not exist"
done < <(grep -rowHE 'D[0-9]{3}' crates scripts packaging docs/ai Cargo.toml \
    --include='*.rs' --include='*.slint' --include='*.toml' --include='*.md' --include='*.sh' \
    --include='lico-session*' | sort -u)

exit "$errors"
