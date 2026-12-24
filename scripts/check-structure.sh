#!/usr/bin/env bash
# Keeps the repo easy to navigate (run by scripts/check.sh): every source file starts with a
# header and stays under MAX_LINES, and the files and decisions named in the docs exist.
set -euo pipefail

cd "$(dirname "$0")/.."

MAX_LINES=450
errors=0
fail() { echo "$1"; errors=1; }

# One awk for all files: a process per file would take seconds.
sources="$(
    find crates \( -name '*.rs' -o -name '*.slint' \) -empty -printf '%p: empty file\n'
    find crates \( -name '*.rs' -o -name '*.slint' \) -print0 | sort -z | xargs -0 awk -v max="$MAX_LINES" '
        FNR == 1 && !/^\/\// { print FILENAME ": no header comment (purpose, main types)" }
        FNR == max + 1 { print FILENAME ": more than " max " lines, split it" }'
)"
[[ -z "$sources" ]] || fail "$sources"

# Paths written as `like/this.rs` in the living docs (roadmap.md and decisions are history).
docs=(AGENTS.md docs/ai/{backlog,changelog,code-map,conventions,design,readme,release,stack,workflow}.md)
while IFS=: read -r doc path; do
    compgen -G "$path" >/dev/null || fail "$doc: \`$path\` does not exist"
done < <(grep -oHE '`(crates|scripts|docs|packaging|i18n)/[A-Za-z0-9_./*-]+`' "${docs[@]}" | tr -d '`' | sort -u)

# The pictures of the README, no more and no less.
pictures="$(diff <(grep -oE 'docs/images/[a-z0-9-]+\.webp' README.md | sort -u) <(find docs/images -type f | sort))" ||
    fail "README.md (<) and docs/images (>) differ:"$'\n'"$pictures"

known=" $(grep -rhoE '^## D[0-9]{3} ' docs/ai/decisions | tr -d '#\n') "
while IFS=: read -r file id; do
    [[ "$known" == *" $id "* ]] || fail "$file: decision $id does not exist"
done < <(grep -rowHE 'D[0-9]{3}' crates scripts packaging docs/ai Cargo.toml \
    --include='*.rs' --include='*.slint' --include='*.toml' --include='*.md' --include='*.sh' \
    --include='lico-session*' | sort -u)

exit "$errors"
