#!/usr/bin/env bash
# Replaces the installed lico with the one of this folder: release build, .deb (cargo-deb),
# installation (even with the same version number), then lico restarted as it was running.
# Settings, library and saves are not touched. The password (sudo) is asked only to install.
# Refuses while a game runs or from lico's dedicated session. Needs `cargo install cargo-deb`.
set -euo pipefail

cd "$(dirname "$0")/.."

lico=/usr/bin/lico
deb="$PWD/target/lico-local.deb"

die() {
    echo "error: $*" >&2
    exit 1
}

# Pid of the installed lico running under process name $1 (development builds are ignored).
installed_pid() {
    local pid
    for pid in $(pgrep -u "$UID" -x "$1" || true); do
        # " (deleted)": the file was replaced since that process started.
        case "$(readlink "/proc/$pid/exe" || true)" in
            "$lico" | "$lico"*" (deleted)")
                echo "$pid"
                return
                ;;
        esac
    done
}

# Name of what a running lico is playing, if anything: a game is a child of lico's process,
# except Steam's, which are children of Steam (its `reaper`, not the first-run installers).
running_game() {
    local pid
    pid="$(installed_pid lico)"
    [[ -n "$pid" ]] || return 0
    ps -o comm= --ppid "$pid" | grep -vxE 'lico-guard|steam|steam\.sh|sh' | head -n1 || true
    pgrep -u "$UID" -af 'reaper SteamLaunch AppId=' | grep -v ' Install=' | head -n1 | cut -d' ' -f2-4 || true
}

refuse_during_game() {
    local game
    game="$(running_game)"
    [[ -z "$game" ]] || die "a game is running ($game): close it first"
}

wait_end() {
    timeout 30 tail --pid="$1" -f /dev/null || die "lico does not close: restart it yourself"
}

# Same as lico's own `spawn_detached`: lico must outlive this terminal.
start() {
    systemd-run --user --scope --collect --quiet --slice=app.slice "${scope_options[@]}" \
        -- "$lico" "$@" </dev/null >/dev/null 2>&1 &
    disown
}

[[ "$UID" -ne 0 ]] || die "run it as your user, not with sudo"
[[ "${XDG_CURRENT_DESKTOP:-}" != lico ]] || die "go back to the desktop first"
command -v cargo-deb >/dev/null || die "cargo-deb is missing: cargo install cargo-deb"
dpkg-query -W lico >/dev/null 2>&1 || die "lico is not installed from its .deb package"
refuse_during_game

echo "Building..."
cargo build --release --locked --quiet -p app
cargo deb -p app --no-build --quiet --output "$deb"

# The build takes a while: a game may have started meanwhile.
refuse_during_game
echo "Installing (password asked by sudo)..."
sudo apt-get install --yes --quiet --reinstall --allow-downgrades "$deb"
cmp -s target/release/lico "$lico" || echo "note: the installed program differs from the build" >&2

window="$(installed_pid lico)"
if [[ -n "$window" ]]; then
    refuse_during_game
    mapfile -d '' -t arguments <"/proc/$window/cmdline"
    echo "Restarting lico..."
    # A console goes back to the desktop by itself (screens and sound); a window just closes.
    case " ${arguments[*]} " in
        *" --mode console "*) "$lico" --action exit-console || kill "$window" ;;
        *) kill "$window" ;;
    esac
    wait_end "$window"
    scope_options=()
    start "${arguments[@]:1}"
fi
helper="$(installed_pid lico-background)"
if [[ -n "$helper" ]]; then
    echo "Restarting the background helper..."
    kill "$helper"
    wait_end "$helper"
    scope_options=(-p PartOf=graphical-session.target)
    start --background --replace
fi
echo "Done: $("$lico" --version), built from $(git describe --always --dirty)"
