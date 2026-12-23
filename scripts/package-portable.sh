#!/usr/bin/env bash
# Builds the release packages into dist/ like scripts/package.sh, inside an Ubuntu 22.04
# container: a program runs only where the C library is at least as recent as the one it was built
# with, so an old system gives packages for the most distributions (D069). Needs docker.
# Used by the release workflow. LICO_BUILD_IMAGE changes the image.
set -euo pipefail

cd "$(dirname "$0")/.."
rm -rf dist
mkdir -p dist

docker run --rm -i -v "$PWD:/src:ro" -v "$PWD/dist:/out" -e "OWNER=$(id -u):$(id -g)" \
    -e DEBIAN_FRONTEND=noninteractive -e CARGO_INCREMENTAL=0 \
    "${LICO_BUILD_IMAGE:-ubuntu:22.04}" bash -euo pipefail <<'EOF'
apt-get update -q
apt-get install -yq --no-install-recommends ca-certificates curl build-essential clang pkg-config \
    libfontconfig1-dev libfreetype-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev \
    libxrandr-dev libxi-dev libgl1-mesa-dev libudev-dev libsqlite3-dev >/dev/null
curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
. ~/.cargo/env
mkdir /build
tar -C /src --exclude=./target --exclude=./dist --exclude=./outputs --exclude=./.git -c . | tar -C /build -x
cd /build
rustup show active-toolchain >/dev/null 2>&1 || rustup toolchain install
cargo install cargo-deb --locked --quiet
scripts/package.sh
cp dist/* /out/
chown -R "$OWNER" /out
EOF
ls -1 dist
