#!/usr/bin/env bash
# Code map made from the file headers, always up to date.
# Usage: scripts/map.sh            crates with their size and purpose
#        scripts/map.sh <crate>... files of a crate: lines, path, first sentence of the header
set -euo pipefail

cd "$(dirname "$0")/.."

# First sentence of the leading //! or // comment of a file.
purpose() {
    awk '!/^\/\// { exit } { sub(/^\/\/!? ?/, ""); printf "%s ", $0 }' "$1" |
        sed -E 's/\. .*$/./; s/ +$//' | cut -c1-120
}

if [[ $# -eq 0 ]]; then
    for dir in crates/*/; do
        crate="$(basename "$dir")"
        lines="$(find "$dir" \( -name '*.rs' -o -name '*.slint' \) -print0 | xargs -0 cat | wc -l)"
        printf '%6d  %-11s %s\n' "$lines" "$crate" \
            "$(sed -n 's/^description = "lico: \(.*\)"/\1/p' "$dir/Cargo.toml")"
    done
    exit 0
fi

for crate in "$@"; do
    [[ -d "crates/$crate" ]] || { echo "error: no crate named $crate" >&2; exit 1; }
    find "crates/$crate" \( -name '*.rs' -o -name '*.slint' \) | sort | while read -r file; do
        printf '%4d  %s — %s\n' "$(wc -l <"$file")" "${file#"crates/$crate/"}" "$(purpose "$file")"
    done
done
