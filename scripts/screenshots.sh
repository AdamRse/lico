#!/usr/bin/env bash
# Takes the screenshots of the README with an invented library, without touching the user's
# desktop: a virtual KWin in a sandbox with its own empty home and no network.
# Usage: scripts/screenshots.sh              list the shots
#        scripts/screenshots.sh all|<name>...  take them, into outputs/screenshots/ (to look at)
#        scripts/screenshots.sh --install all|<name>...  same, then replace docs/images/*.webp
# The shots are described in `scripts/screenshots/shots.py`. Needs KDE Plasma (kwin_wayland,
# spectacle), bubblewrap and python3-pil.
set -euo pipefail

cd "$(dirname "$0")/.."

install=0
if [[ "${1:-}" == "--install" ]]; then
    install=1
    shift
fi
if [[ $# -eq 0 ]]; then
    exec python3 scripts/screenshots/shots.py
fi
for tool in bwrap kwin_wayland spectacle dbus-run-session; do
    command -v "$tool" >/dev/null || { echo "error: $tool is missing" >&2; exit 1; }
done

cargo build --release --quiet -p app
out="$PWD/outputs/screenshots"
mkdir -p "$out"
run="/run/user/$(id -u)"

# The home is /home/alex: its paths can be seen in the pictures.
bwrap --ro-bind / / --dev-bind /dev /dev --proc /proc --unshare-pid --unshare-net --die-with-parent \
    --tmpfs /home --dir /home/alex --tmpfs "$run" --tmpfs /tmp \
    --ro-bind "$PWD" /tmp/repo --bind "$out" /tmp/out --chdir /tmp \
    --clearenv --setenv PATH /home/alex/bin:/usr/local/bin:/usr/bin:/bin --setenv HOME /home/alex \
    --setenv USER alex --setenv LANG fr_FR.UTF-8 --setenv XDG_RUNTIME_DIR "$run" \
    --setenv PYTHONDONTWRITEBYTECODE 1 \
    python3 /tmp/repo/scripts/screenshots/take.py "$@"

if ((install)); then
    names=("$@")
    [[ "$1" != all ]] || mapfile -t names < <(python3 scripts/screenshots/shots.py)
    for name in "${names[@]}"; do
        cp "$out/$name.webp" docs/images/
    done
    echo "Copied into docs/images/."
else
    echo "Look at them in outputs/screenshots/."
fi
