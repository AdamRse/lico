#!/usr/bin/env bash
# Prepares a release: asks the new version, runs the quality gate, bumps the workspace version,
# turns "À venir" of CHANGELOG.md into the notes of this version (text of the GitHub release),
# commits `chore(release): vX.Y.Z` on a new branch `release/vX.Y.Z` and pushes it.
# The GitHub release itself is created by `.github/workflows/release.yml` when the PR is merged.
# Usage: scripts/release.sh [X.Y.Z|X.Y]   (asks interactively when no version is given)
set -euo pipefail

cd "$(dirname "$0")/.."

die() {
    echo "error: $*" >&2
    exit 1
}

# Version of [workspace.package] in Cargo.toml.
current_version() {
    awk '/^\[workspace.package\]/{s=1;next} /^\[/{s=0} s && /^version *=/{gsub(/[" ]/,"",$0); sub(/version=/,""); print; exit}' Cargo.toml
}

# Normalises X.Y to X.Y.0; fails on anything else than X.Y or X.Y.Z.
normalise() {
    local v="$1"
    if [[ "$v" =~ ^[0-9]+\.[0-9]+$ ]]; then
        v="$v.0"
    fi
    [[ "$v" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || return 1
    echo "$v"
}

# True when $1 > $2 (semantic version comparison).
greater() {
    [[ "$1" != "$2" ]] && [[ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | tail -n1)" == "$1" ]]
}

current="$(current_version)"
[[ -n "$current" ]] || die "cannot read the version in Cargo.toml"
echo "Current version: $current"

input="${1:-}"
if [[ -z "$input" ]]; then
    read -rp "New version (X.Y.Z or X.Y): " input
fi
new="$(normalise "$input")" || die "invalid version '$input' (expected X.Y.Z or X.Y)"
greater "$new" "$current" || die "$new is not greater than $current"

branch="release/v$new"
[[ -z "$(git status --porcelain)" ]] || die "working tree not clean: commit or stash first"
git rev-parse --verify --quiet "refs/heads/$branch" >/dev/null && die "branch $branch already exists"
git ls-remote --exit-code --tags origin "v$new" >/dev/null 2>&1 && die "tag v$new already exists on origin"

notes="$(scripts/release-notes.sh next)" || die "write what is new for the user in CHANGELOG.md, then commit it"
grep -qF "## $new " CHANGELOG.md && die "CHANGELOG.md already has a section $new"
printf '\nText of the GitHub release:\n\n%s\n\n' "$notes"

echo "Running the quality gate..."
scripts/check.sh
echo "Checking the release build..."
cargo build --release --quiet -p app

git switch -c "$branch"
# Only the [workspace.package] version line changes; crates inherit it.
sed -i "/^\[workspace.package\]/,/^\[/ s/^version = \"$current\"/version = \"$new\"/" Cargo.toml
[[ "$(current_version)" == "$new" ]] || die "version bump failed"
cargo update --workspace --quiet # refreshes Cargo.lock for the new version only
# The points waiting under "À venir" get the version and the date; an empty "À venir" stays above.
sed -i "s/^## À venir\$/## À venir\n\n## $new — $(date +%F)/" CHANGELOG.md
[[ "$(scripts/release-notes.sh "$new")" == "$notes" ]] || die "CHANGELOG.md was not updated as expected"
git add Cargo.toml Cargo.lock CHANGELOG.md
git commit -m "chore(release): v$new"
git push -u origin "$branch"
git switch -

echo
echo "Branch $branch pushed."
target="$(git rev-parse --abbrev-ref origin/HEAD 2>/dev/null | sed 's#^origin/##')"
echo "Open a pull request from $branch into ${target:-main} on GitHub and merge it:"
echo "the release v$new (.deb + .tar.gz) is then built and published automatically."
