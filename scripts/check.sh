#!/usr/bin/env bash
# Quality gate: structure (headers, file size, doc links), format, lint, tests. Must pass before every commit (and in CI).
# The checks run at the same time (cargo itself makes the builds wait for each other).
# Quiet on success; prints the output of every failing check and exits non-zero on failure.
set -uo pipefail

cd "$(dirname "$0")/.."

logs="$(mktemp -d)"
trap 'rm -rf "$logs"' EXIT
names=()
pids=()

run() {
    local name="$1"
    shift
    "$@" >"$logs/$name" 2>&1 &
    names+=("$name")
    pids+=("$!")
}

run "structure" scripts/check-structure.sh
run "fmt" cargo fmt --all --check
run "clippy" cargo clippy --workspace --all-targets --quiet -- -D warnings
# Together, the same tests as `cargo test --workspace`.
run "unit-tests" cargo test --workspace --quiet --lib --bins --examples
run "integration-tests" cargo test --workspace --quiet --test '*'
run "doc-tests" cargo test --workspace --quiet --doc

failed=0
for i in "${!names[@]}"; do
    if wait "${pids[$i]}"; then
        echo "ok   ${names[$i]}"
    else
        echo "FAIL ${names[$i]}"
        cat "$logs/${names[$i]}"
        failed=1
    fi
done
((failed == 0)) && echo "All checks passed."
exit "$failed"
