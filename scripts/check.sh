#!/usr/bin/env bash
# Quality gate: structure (headers, file size, doc links), format, lint, tests. Must pass before every commit (and in CI).
# Quiet on success; prints the failing tool's output and exits non-zero on failure.
set -uo pipefail

cd "$(dirname "$0")/.."

run() {
    local name="$1"
    shift
    local out
    if out="$("$@" 2>&1)"; then
        echo "ok   $name"
    else
        echo "FAIL $name"
        echo "$out"
        exit 1
    fi
}

run "structure" scripts/check-structure.sh
run "fmt" cargo fmt --all --check
run "clippy" cargo clippy --workspace --all-targets --quiet -- -D warnings
run "test" cargo test --workspace --quiet
echo "All checks passed."
