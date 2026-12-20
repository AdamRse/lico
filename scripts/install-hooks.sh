#!/usr/bin/env bash
# Installs a git pre-commit hook that runs scripts/check.sh (optional, local only).
set -euo pipefail

root="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
hook="$root/.git/hooks/pre-commit"

cat > "$hook" <<'HOOK'
#!/usr/bin/env bash
exec "$(git rev-parse --show-toplevel)/scripts/check.sh"
HOOK
chmod +x "$hook"
echo "Pre-commit hook installed: $hook"
