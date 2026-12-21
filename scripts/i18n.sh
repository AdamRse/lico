#!/usr/bin/env bash
# Updates the gettext catalogs i18n/<lang>/LC_MESSAGES/<crate>.po from the @tr(...) strings.
# Slint bundles translations per compiled crate, so each UI crate gets its own catalog holding
# its strings plus the ui-kit ones it embeds. Existing translations are kept (new strings are
# added with an empty msgstr; translate them, then rebuild). Needs: cargo install slint-tr-extractor
# Usage: scripts/i18n.sh
set -euo pipefail

cd "$(dirname "$0")/.."

LANGS=(fr)
KIT_DIRS=(crates/ui-kit/ui)

command -v slint-tr-extractor >/dev/null ||
    { echo "error: install the extractor first: cargo install slint-tr-extractor" >&2; exit 1; }

# crate name -> its own .slint folders (ui-kit also extracts its gallery example).
declare -A CRATE_DIRS=(
    [ui-kit]="crates/ui-kit/examples"
    [ui-console]="crates/ui-console/ui"
    [ui-desktop]="crates/ui-desktop/ui"
)

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"

for crate in "${!CRATE_DIRS[@]}"; do
    dirs=()
    for d in ${CRATE_DIRS[$crate]} "${KIT_DIRS[@]}"; do
        [[ -d "$d" ]] && dirs+=("$d")
    done
    mapfile -t files < <(find "${dirs[@]}" -name '*.slint' | sort)
    own="$(find ${CRATE_DIRS[$crate]} -name '*.slint' 2>/dev/null | head -n1 || true)"
    if [[ -z "$own" ]]; then
        continue # crate has no UI files yet
    fi
    for lang in "${LANGS[@]}"; do
        po="i18n/$lang/LC_MESSAGES/$crate.po"
        mkdir -p "$(dirname "$po")"
        join=()
        # --join-existing would keep the old `#:` locations and append new ones on every run:
        # drop them first, the extractor writes the current ones again.
        [[ -f "$po" ]] && { sed -i '/^#:/d' "$po"; join=(--join-existing); }
        slint-tr-extractor --no-default-translation-context "${join[@]}" \
            --package-name lico --package-version "$version" -o "$po" "${files[@]}"
        sed -i 's/^"Language: \\n"$/"Language: '"$lang"'\\n"/' "$po"
        # Untranslated = `msgstr ""` not followed by a continuation line (header excluded).
        missing="$(awk 'p && !/^"/{n++} {p=0} /^msgstr ""$/ && NR>3{p=1} END{if (p) n++; print n+0}' "$po")"
        echo "$po: $missing untranslated"
    done
done
