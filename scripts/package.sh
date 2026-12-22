#!/usr/bin/env bash
# Builds the release packages into dist/: lico_<version>_<arch>.deb (cargo-deb) and
# lico-<version>-<arch>-linux.tar.gz (binary + install.sh + menu entry, icon, udev rule, session/ + README + LICENSE).
# Used by the release workflow; can be run locally (needs `cargo install cargo-deb`).
set -euo pipefail

cd "$(dirname "$0")/.."

version="$(cargo metadata --no-deps --format-version 1 |
    sed -n 's/.*"name":"app","version":"\([^"]*\)".*/\1/p')"
[[ -n "$version" ]] || { echo "error: cannot read the version" >&2; exit 1; }
arch="$(uname -m)"

rm -rf dist
mkdir -p dist

cargo build --release --locked -p app
cargo deb -p app --no-build --output dist/

stage="dist/lico-$version-$arch-linux"
mkdir -p "$stage"
cp target/release/lico packaging/install.sh packaging/lico.desktop packaging/lico.svg \
    packaging/70-lico-gamepads.rules README.md LICENSE.md "$stage/"
cp -r packaging/session "$stage/session"
tar -C dist -czf "$stage.tar.gz" "$(basename "$stage")"
rm -rf "$stage"

ls -1 dist
